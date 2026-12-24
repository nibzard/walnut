#include <ctype.h>
#include <errno.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "lua.h"
#include "lauxlib.h"
#include "lualib.h"

__attribute__((import_module("walnut"), import_name("effect")))
extern int32_t walnut_effect_raw(int32_t req_ptr, int32_t req_len, int32_t out_ptr, int32_t out_cap);

__attribute__((import_module("walnut"), import_name("lua_try")))
extern void walnut_eh_try(int32_t L, int32_t lj, int32_t f, int32_t ud);

__attribute__((import_module("walnut"), import_name("lua_throw")))
__attribute__((noreturn))
extern void walnut_eh_throw(int32_t lj);

static char g_err_buf[4096];
static int32_t g_err_len = 0;

static char *g_eff_buf = NULL;
static int32_t g_eff_cap = 0;
static const int32_t EFF_INIT_CAP = 262144;

#include <time.h>

clock_t clock(void) {
    return 0;
}

typedef void (*WalnutPfunc)(void *L, void *ud);

__attribute__((export_name("call_pfunc")))
void walnut_call_pfunc(int32_t L, int32_t f, int32_t ud) {
    ((WalnutPfunc)(uintptr_t)f)((void *)(uintptr_t)L, (void *)(uintptr_t)ud);
}

__attribute__((noinline))
void walnut_lua_try(int32_t L, int32_t lj, int32_t f, int32_t ud) {
    volatile int32_t anchor = lj;
    (void)anchor;
    walnut_eh_try(L, lj, f, ud);
}

__attribute__((noreturn))
void walnut_lua_throw_exn(int32_t lj) {
    walnut_eh_throw(lj);
}

__attribute__((noreturn))
static void walnut_abort_with_error(lua_State *L) {
    const char *msg = lua_tostring(L, -1);
    if (!msg) msg = "lua runtime error";
    size_t n = strlen(msg);
    if (n >= sizeof(g_err_buf)) n = sizeof(g_err_buf) - 1;
    memcpy(g_err_buf, msg, n);
    g_err_buf[n] = '\0';
    g_err_len = (int32_t)n;
    __builtin_trap();
}

__attribute__((export_name("last_error_ptr")))
int32_t last_error_ptr(void) {
    return (int32_t)(uintptr_t)g_err_buf;
}

__attribute__((export_name("last_error_len")))
int32_t last_error_len(void) {
    return g_err_len;
}

__attribute__((export_name("alloc")))
int32_t walnut_alloc(int32_t size) {
    if (size <= 0) size = 1;
    void *p = malloc((size_t)size);
    return (int32_t)(uintptr_t)p;
}

__attribute__((export_name("dealloc")))
void walnut_dealloc(int32_t ptr, int32_t size) {
    (void)size;
    free((void *)(uintptr_t)ptr);
}

typedef struct {
    char *data;
    size_t len;
    size_t cap;
} StrBuf;

static void sb_init(StrBuf *sb, size_t cap) {
    sb->data = (char *)malloc(cap);
    sb->len = 0;
    sb->cap = cap;
}

static void sb_grow(StrBuf *sb, size_t need) {
    if (sb->len + need <= sb->cap) return;
    size_t ncap = sb->cap ? sb->cap * 2 : 256;
    while (ncap < sb->len + need) ncap *= 2;
    sb->data = (char *)realloc(sb->data, ncap);
    sb->cap = ncap;
}

static void sb_put(StrBuf *sb, char c) {
    sb_grow(sb, 1);
    sb->data[sb->len++] = c;
}

static void sb_puts(StrBuf *sb, const char *s, size_t n) {
    sb_grow(sb, n);
    memcpy(sb->data + sb->len, s, n);
    sb->len += n;
}

static void sb_cstr(StrBuf *sb, const char *s) {
    sb_puts(sb, s, strlen(s));
}

static void json_escape(StrBuf *sb, const char *s, size_t n) {
    sb_put(sb, '"');
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        switch (c) {
            case '"': sb_puts(sb, "\\\"", 2); break;
            case '\\': sb_puts(sb, "\\\\", 2); break;
            case '\b': sb_puts(sb, "\\b", 2); break;
            case '\f': sb_puts(sb, "\\f", 2); break;
            case '\n': sb_puts(sb, "\\n", 2); break;
            case '\r': sb_puts(sb, "\\r", 2); break;
            case '\t': sb_puts(sb, "\\t", 2); break;
            default:
                if (c < 0x20) {
                    char tmp[7];
                    snprintf(tmp, sizeof(tmp), "\\u%04x", c);
                    sb_puts(sb, tmp, 6);
                } else {
                    sb_put(sb, (char)c);
                }
        }
    }
    sb_put(sb, '"');
}

typedef struct {
    const char *key;
    size_t len;
} KeySlice;

static int cmp_key(const void *a, const void *b) {
    const KeySlice *ka = (const KeySlice *)a;
    const KeySlice *kb = (const KeySlice *)b;
    size_t m = ka->len < kb->len ? ka->len : kb->len;
    int r = memcmp(ka->key, kb->key, m);
    if (r != 0) return r;
    return ka->len < kb->len ? -1 : (ka->len > kb->len ? 1 : 0);
}

static void json_encode_val(lua_State *L, int idx, StrBuf *sb, int depth) {
    if (depth > 64) luaL_error(L, "json_encode: nesting too deep");
    idx = lua_absindex(L, idx);
    int t = lua_type(L, idx);
    switch (t) {
        case LUA_TNIL:
            sb_puts(sb, "null", 4);
            break;
        case LUA_TBOOLEAN:
            if (lua_toboolean(L, idx)) sb_puts(sb, "true", 4);
            else sb_puts(sb, "false", 5);
            break;
        case LUA_TNUMBER:
            if (lua_isinteger(L, idx)) {
                char tmp[32];
                int n = snprintf(tmp, sizeof(tmp), "%lld", (long long)lua_tointeger(L, idx));
                sb_puts(sb, tmp, (size_t)n);
            } else {
                double d = lua_tonumber(L, idx);
                if (!isfinite(d)) {
                    sb_puts(sb, "null", 4);
                } else {
                    char tmp[64];
                    int n = snprintf(tmp, sizeof(tmp), "%.17g", d);
                    sb_puts(sb, tmp, (size_t)n);
                }
            }
            break;
        case LUA_TSTRING: {
            size_t len = 0;
            const char *s = lua_tolstring(L, idx, &len);
            json_escape(sb, s, len);
            break;
        }
        case LUA_TTABLE: {
            lua_Integer max_i = 0;
            size_t count = 0;
            int is_array = 1;
            lua_pushnil(L);
            while (lua_next(L, idx) != 0) {
                count++;
                if (is_array) {
                    if (lua_type(L, -2) == LUA_TNUMBER && lua_isinteger(L, -2)) {
                        lua_Integer k = lua_tointeger(L, -2);
                        if (k > 0) {
                            if (k > max_i) max_i = k;
                        } else {
                            is_array = 0;
                        }
                    } else {
                        is_array = 0;
                    }
                }
                lua_pop(L, 1);
            }
            if (count == 0) {
                sb_puts(sb, "{}", 2);
                break;
            }
            if (is_array && (size_t)max_i == count) {
                sb_put(sb, '[');
                for (lua_Integer i = 1; i <= max_i; i++) {
                    if (i > 1) sb_put(sb, ',');
                    lua_geti(L, idx, i);
                    json_encode_val(L, -1, sb, depth + 1);
                    lua_pop(L, 1);
                }
                sb_put(sb, ']');
            } else {
                KeySlice *keys = (KeySlice *)malloc(count * sizeof(KeySlice));
                size_t kn = 0;
                lua_pushnil(L);
                while (lua_next(L, idx) != 0) {
                    if (lua_type(L, -2) == LUA_TSTRING) {
                        size_t kl = 0;
                        const char *ks = lua_tolstring(L, -2, &kl);
                        keys[kn].key = ks;
                        keys[kn].len = kl;
                        kn++;
                    }
                    lua_pop(L, 1);
                }
                qsort(keys, kn, sizeof(KeySlice), cmp_key);
                sb_put(sb, '{');
                for (size_t i = 0; i < kn; i++) {
                    if (i > 0) sb_put(sb, ',');
                    json_escape(sb, keys[i].key, keys[i].len);
                    sb_put(sb, ':');
                    lua_pushlstring(L, keys[i].key, keys[i].len);
                    lua_gettable(L, idx);
                    json_encode_val(L, -1, sb, depth + 1);
                    lua_pop(L, 1);
                }
                sb_put(sb, '}');
                free(keys);
            }
            break;
        }
        default:
            luaL_error(L, "json_encode: unsupported type %s", lua_typename(L, t));
    }
}

typedef struct {
    const char *s;
    size_t len;
    size_t pos;
} JsonParser;

static void jp_ws(JsonParser *p) {
    while (p->pos < p->len) {
        char c = p->s[p->pos];
        if (c == ' ' || c == '\t' || c == '\n' || c == '\r') p->pos++;
        else break;
    }
}

static int jp_hex4(JsonParser *p, uint32_t *out) {
    if (p->pos + 4 > p->len) return 0;
    uint32_t v = 0;
    for (int i = 0; i < 4; i++) {
        char c = p->s[p->pos++];
        v <<= 4;
        if (c >= '0' && c <= '9') v |= (uint32_t)(c - '0');
        else if (c >= 'a' && c <= 'f') v |= (uint32_t)(c - 'a' + 10);
        else if (c >= 'A' && c <= 'F') v |= (uint32_t)(c - 'A' + 10);
        else return 0;
    }
    *out = v;
    return 1;
}

static void sb_utf8(StrBuf *sb, uint32_t cp) {
    if (cp < 0x80) {
        sb_put(sb, (char)cp);
    } else if (cp < 0x800) {
        sb_put(sb, (char)(0xC0 | (cp >> 6)));
        sb_put(sb, (char)(0x80 | (cp & 0x3F)));
    } else if (cp < 0x10000) {
        sb_put(sb, (char)(0xE0 | (cp >> 12)));
        sb_put(sb, (char)(0x80 | ((cp >> 6) & 0x3F)));
        sb_put(sb, (char)(0x80 | (cp & 0x3F)));
    } else {
        sb_put(sb, (char)(0xF0 | (cp >> 18)));
        sb_put(sb, (char)(0x80 | ((cp >> 12) & 0x3F)));
        sb_put(sb, (char)(0x80 | ((cp >> 6) & 0x3F)));
        sb_put(sb, (char)(0x80 | (cp & 0x3F)));
    }
}

static void jp_string(lua_State *L, JsonParser *p) {
    p->pos++;
    StrBuf sb;
    sb_init(&sb, 64);
    while (p->pos < p->len) {
        char c = p->s[p->pos++];
        if (c == '"') {
            lua_pushlstring(L, sb.data, sb.len);
            free(sb.data);
            return;
        }
        if (c == '\\') {
            if (p->pos >= p->len) break;
            char e = p->s[p->pos++];
            switch (e) {
                case '"': sb_put(&sb, '"'); break;
                case '\\': sb_put(&sb, '\\'); break;
                case '/': sb_put(&sb, '/'); break;
                case 'b': sb_put(&sb, '\b'); break;
                case 'f': sb_put(&sb, '\f'); break;
                case 'n': sb_put(&sb, '\n'); break;
                case 'r': sb_put(&sb, '\r'); break;
                case 't': sb_put(&sb, '\t'); break;
                case 'u': {
                    uint32_t cp = 0;
                    if (!jp_hex4(p, &cp)) {
                        free(sb.data);
                        luaL_error(L, "json_decode: invalid \\u escape");
                    }
                    if (cp >= 0xD800 && cp <= 0xDBFF && p->pos + 2 <= p->len &&
                        p->s[p->pos] == '\\' && p->s[p->pos + 1] == 'u') {
                        p->pos += 2;
                        uint32_t low = 0;
                        if (jp_hex4(p, &low) && low >= 0xDC00 && low <= 0xDFFF) {
                            cp = 0x10000 + (((cp - 0xD800) << 10) | (low - 0xDC00));
                        }
                    }
                    sb_utf8(&sb, cp);
                    break;
                }
                default:
                    free(sb.data);
                    luaL_error(L, "json_decode: invalid escape");
            }
        } else {
            sb_put(&sb, c);
        }
    }
    free(sb.data);
    luaL_error(L, "json_decode: unterminated string");
}

static void jp_value(lua_State *L, JsonParser *p, int depth);

static void jp_value(lua_State *L, JsonParser *p, int depth) {
    if (depth > 64) luaL_error(L, "json_decode: nesting too deep");
    jp_ws(p);
    if (p->pos >= p->len) luaL_error(L, "json_decode: unexpected end");
    char c = p->s[p->pos];
    if (c == '"') {
        jp_string(L, p);
        return;
    }
    if (c == '{') {
        p->pos++;
        lua_newtable(L);
        jp_ws(p);
        if (p->pos < p->len && p->s[p->pos] == '}') {
            p->pos++;
            return;
        }
        while (1) {
            jp_ws(p);
            if (p->pos >= p->len || p->s[p->pos] != '"') luaL_error(L, "json_decode: expected key");
            jp_string(L, p);
            jp_ws(p);
            if (p->pos >= p->len || p->s[p->pos] != ':') luaL_error(L, "json_decode: expected :");
            p->pos++;
            jp_value(L, p, depth + 1);
            lua_rawset(L, -3);
            jp_ws(p);
            if (p->pos < p->len && p->s[p->pos] == ',') {
                p->pos++;
            } else if (p->pos < p->len && p->s[p->pos] == '}') {
                p->pos++;
                return;
            } else {
                luaL_error(L, "json_decode: expected , or }");
            }
        }
    }
    if (c == '[') {
        p->pos++;
        lua_newtable(L);
        jp_ws(p);
        if (p->pos < p->len && p->s[p->pos] == ']') {
            p->pos++;
            return;
        }
        lua_Integer idx = 1;
        while (1) {
            jp_value(L, p, depth + 1);
            lua_rawseti(L, -2, idx++);
            jp_ws(p);
            if (p->pos < p->len && p->s[p->pos] == ',') {
                p->pos++;
            } else if (p->pos < p->len && p->s[p->pos] == ']') {
                p->pos++;
                return;
            } else {
                luaL_error(L, "json_decode: expected , or ]");
            }
        }
    }
    if (c == 't' && p->pos + 4 <= p->len && memcmp(p->s + p->pos, "true", 4) == 0) {
        p->pos += 4;
        lua_pushboolean(L, 1);
        return;
    }
    if (c == 'f' && p->pos + 5 <= p->len && memcmp(p->s + p->pos, "false", 5) == 0) {
        p->pos += 5;
        lua_pushboolean(L, 0);
        return;
    }
    if (c == 'n' && p->pos + 4 <= p->len && memcmp(p->s + p->pos, "null", 4) == 0) {
        p->pos += 4;
        lua_pushnil(L);
        return;
    }
    if (c == '-' || (c >= '0' && c <= '9')) {
        size_t start = p->pos;
        int is_float = 0;
        if (p->s[p->pos] == '-') p->pos++;
        while (p->pos < p->len && p->s[p->pos] >= '0' && p->s[p->pos] <= '9') p->pos++;
        if (p->pos < p->len && p->s[p->pos] == '.') {
            is_float = 1;
            p->pos++;
            while (p->pos < p->len && p->s[p->pos] >= '0' && p->s[p->pos] <= '9') p->pos++;
        }
        if (p->pos < p->len && (p->s[p->pos] == 'e' || p->s[p->pos] == 'E')) {
            is_float = 1;
            p->pos++;
            if (p->pos < p->len && (p->s[p->pos] == '+' || p->s[p->pos] == '-')) p->pos++;
            while (p->pos < p->len && p->s[p->pos] >= '0' && p->s[p->pos] <= '9') p->pos++;
        }
        size_t n = p->pos - start;
        char tmp[128];
        if (n >= sizeof(tmp)) luaL_error(L, "json_decode: number too long");
        memcpy(tmp, p->s + start, n);
        tmp[n] = '\0';
        if (!is_float) {
            char *endp = NULL;
            errno = 0;
            long long iv = strtoll(tmp, &endp, 10);
            if (errno == 0 && endp == tmp + n) {
                lua_pushinteger(L, (lua_Integer)iv);
                return;
            }
        }
        lua_pushnumber(L, strtod(tmp, NULL));
        return;
    }
    luaL_error(L, "json_decode: unexpected character");
}

static int l_json_encode(lua_State *L) {
    StrBuf sb;
    sb_init(&sb, 128);
    json_encode_val(L, 1, &sb, 0);
    lua_pushlstring(L, sb.data, sb.len);
    free(sb.data);
    return 1;
}

static int l_json_decode(lua_State *L) {
    size_t len = 0;
    const char *s = luaL_checklstring(L, 1, &len);
    JsonParser p = { s, len, 0 };
    jp_value(L, &p, 0);
    return 1;
}

static int l_effect(lua_State *L) {
    const char *req = NULL;
    size_t req_len = 0;
    StrBuf sb = { NULL, 0, 0 };
    if (lua_type(L, 1) == LUA_TSTRING) {
        req = lua_tolstring(L, 1, &req_len);
    } else {
        sb_init(&sb, 256);
        json_encode_val(L, 1, &sb, 0);
        req = sb.data;
        req_len = sb.len;
    }
    if (!g_eff_buf) {
        g_eff_buf = (char *)malloc((size_t)EFF_INIT_CAP);
        if (!g_eff_buf) {
            if (sb.data) free(sb.data);
            return luaL_error(L, "out of memory for effect buffer");
        }
        g_eff_cap = EFF_INIT_CAP;
    }
    int32_t out_len = walnut_effect_raw(
        (int32_t)(uintptr_t)req,
        (int32_t)req_len,
        (int32_t)(uintptr_t)g_eff_buf,
        g_eff_cap
    );
    if (out_len < 0) {
        int32_t needed = -out_len;
        char *grown = (char *)realloc(g_eff_buf, (size_t)needed);
        if (!grown) {
            if (sb.data) free(sb.data);
            return luaL_error(L, "out of memory growing effect buffer to %d bytes", needed);
        }
        g_eff_buf = grown;
        g_eff_cap = needed;
        out_len = walnut_effect_raw(
            (int32_t)(uintptr_t)req,
            (int32_t)req_len,
            (int32_t)(uintptr_t)g_eff_buf,
            g_eff_cap
        );
    }
    if (sb.data) free(sb.data);
    if (out_len < 0) return luaL_error(L, "effect failed");
    JsonParser p = { g_eff_buf, (size_t)out_len, 0 };
    jp_value(L, &p, 0);
    return 1;
}

static const char *SHIM_LUA =
"local function check_err(r)\n"
"  if type(r) == 'table' and r.error ~= nil then error(tostring(r.error), 2) end\n"
"  return r\n"
"end\n"
"function walnut.sql_query(query, params)\n"
"  local req = { kind = 'sql_query', query = query }\n"
"  if params ~= nil then req.params = params end\n"
"  local resp = check_err(walnut.effect(req))\n"
"  local cols = resp.columns or {}\n"
"  local raw = resp.rows or {}\n"
"  local out = {}\n"
"  for i = 1, #raw do\n"
"    local row = {}\n"
"    local src = raw[i]\n"
"    for j = 1, #cols do\n"
"      row[cols[j]] = src[j]\n"
"    end\n"
"    out[i] = row\n"
"  end\n"
"  return out\n"
"end\n"
"function walnut.sql_exec(query)\n"
"  return check_err(walnut.effect({ kind = 'sql_exec', query = query }))\n"
"end\n"
"function walnut.fs_read(path)\n"
"  return check_err(walnut.effect({ kind = 'fs_read', path = path }))\n"
"end\n"
"function walnut.fs_write(path, content)\n"
"  return check_err(walnut.effect({ kind = 'fs_write', path = path, content = content }))\n"
"end\n"
"function walnut.clock_now()\n"
"  return check_err(walnut.effect({ kind = 'clock_now' })).unix_ms\n"
"end\n"
"function walnut.rand_u64()\n"
"  return check_err(walnut.effect({ kind = 'rand_u64' })).value\n"
"end\n"
"function walnut.host(operation, arguments)\n"
"  local req = { kind = 'host_call', operation = operation }\n"
"  if arguments ~= nil then req.arguments = arguments end\n"
"  return check_err(walnut.effect(req))\n"
"end\n"
"function walnut.mcp(server, tool, arguments)\n"
"  local args = { server = server, tool = tool, arguments = arguments or {} }\n"
"  return walnut.host('mcp_call', args)\n"
"end\n"
"function walnut.mcp_read(server, uri)\n"
"  return walnut.host('mcp_read', { server = server, uri = uri })\n"
"end\n";

static StrBuf g_print_buf = { NULL, 0, 0 };

static int l_print(lua_State *L) {
    int n = lua_gettop(L);
    for (int i = 1; i <= n; i++) {
        if (i > 1) sb_put(&g_print_buf, '\t');
        size_t len = 0;
        const char *s = luaL_tolstring(L, i, &len);
        sb_puts(&g_print_buf, s, len);
        lua_pop(L, 1);
    }
    sb_put(&g_print_buf, '\n');
    return 0;
}

static void open_stripped_libs(lua_State *L) {
    static const luaL_Reg libs[] = {
        { LUA_GNAME, luaopen_base },
        { LUA_TABLIBNAME, luaopen_table },
        { LUA_STRLIBNAME, luaopen_string },
        { LUA_MATHLIBNAME, luaopen_math },
        { LUA_UTF8LIBNAME, luaopen_utf8 },
        { NULL, NULL }
    };
    for (const luaL_Reg *lib = libs; lib->func; lib++) {
        luaL_requiref(L, lib->name, lib->func, 1);
        lua_pop(L, 1);
    }
    lua_pushnil(L);
    lua_setglobal(L, "dofile");
    lua_pushnil(L);
    lua_setglobal(L, "loadfile");
    lua_pushcfunction(L, l_print);
    lua_setglobal(L, "print");
}

__attribute__((export_name("run")))
int64_t walnut_run(int32_t in_ptr, int32_t in_len) {
    g_err_len = 0;
    g_print_buf.len = 0;
    if (!g_print_buf.data) sb_init(&g_print_buf, 256);

    lua_State *L = luaL_newstate();
    if (!L) {
        const char *msg = "failed to allocate lua state";
        memcpy(g_err_buf, msg, strlen(msg) + 1);
        g_err_len = (int32_t)strlen(msg);
        __builtin_trap();
    }
    open_stripped_libs(L);

    lua_newtable(L);
    lua_pushcfunction(L, l_effect);
    lua_setfield(L, -2, "effect");
    lua_pushcfunction(L, l_json_encode);
    lua_setfield(L, -2, "json_encode");
    lua_pushcfunction(L, l_json_decode);
    lua_setfield(L, -2, "json_decode");
    lua_setglobal(L, "walnut");

    if (luaL_loadbuffer(L, SHIM_LUA, strlen(SHIM_LUA), "@walnut_shim") != LUA_OK ||
        lua_pcall(L, 0, 0, 0) != LUA_OK) {
        walnut_abort_with_error(L);
    }

    const char *raw = (const char *)(uintptr_t)in_ptr;
    size_t raw_len = (size_t)in_len;
    const char *code = raw;
    size_t code_len = raw_len;

    if (raw_len > 0 && raw[0] == '{') {
        JsonParser p = { raw, raw_len, 0 };
        jp_value(L, &p, 0);
        if (lua_istable(L, -1)) {
            lua_getfield(L, -1, "input");
            lua_setglobal(L, "INPUT");
            lua_getfield(L, -1, "code");
            if (lua_isstring(L, -1)) {
                code = lua_tolstring(L, -1, &code_len);
            }
        }
    }

    if (luaL_loadbuffer(L, code, code_len, "@walnut") != LUA_OK) {
        walnut_abort_with_error(L);
    }
    if (lua_pcall(L, 0, 1, 0) != LUA_OK) {
        walnut_abort_with_error(L);
    }

    StrBuf out;
    sb_init(&out, 256);
    if (lua_isnil(L, -1) && g_print_buf.len > 0) {
        size_t plen = g_print_buf.len;
        if (plen > 0 && g_print_buf.data[plen - 1] == '\n') plen--;
        sb_puts(&out, g_print_buf.data, plen);
    } else {
        json_encode_val(L, -1, &out, 0);
    }

    lua_close(L);

    uint64_t packed = ((uint64_t)(uint32_t)(uintptr_t)out.data << 32) | (uint64_t)(uint32_t)out.len;
    return (int64_t)packed;
}

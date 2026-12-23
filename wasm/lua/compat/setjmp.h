#ifndef WALNUT_COMPAT_SETJMP_H
#define WALNUT_COMPAT_SETJMP_H
#include <stdint.h>
typedef int jmp_buf[1];
extern void walnut_lua_try(int32_t L, int32_t lj, int32_t f, int32_t ud);
__attribute__((noreturn)) extern void walnut_lua_throw_exn(int32_t lj);
#endif

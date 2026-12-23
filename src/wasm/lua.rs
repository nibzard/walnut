use crate::Result;
#[cfg(feature = "lua")]
use crate::wasm::{
    DEFAULT_FUEL, DEFAULT_MEMORY, MAX_MEMORY, call_json_abi, configure_deadline, engine,
    runtime::{Kernel, link_effect},
};
use rusqlite::Connection;
#[cfg(feature = "lua")]
use std::{
    cell::RefCell,
    sync::LazyLock,
    time::{Duration, Instant},
};
#[cfg(feature = "lua")]
use wasmtime::{Func, Instance, Linker, Module, Store, StoreLimits, StoreLimitsBuilder};
#[cfg(feature = "lua")]
use wasmtime_wasi::WasiCtxBuilder;
#[cfg(feature = "lua")]
use wasmtime_wasi::p1::{self, WasiP1Ctx};

#[cfg(feature = "lua")]
pub const LUA_WASM: &[u8] = include_bytes!("../../wasm/lua/lua.wasm");

#[cfg(feature = "lua")]
fn load_lua_module() -> Module {
    if let Some(dir) =
        std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache/walnut"))
    {
        let key = crate::wasm::host_precompile_key();
        let hash = crate::sha256(LUA_WASM);
        let path = dir.join(format!("lua-{key}-{}.cwasm", &hash[..16]));
        if path.is_file()
            && let Ok(m) = unsafe { Module::deserialize_file(engine(), &path) }
        {
            return m;
        }
        if std::fs::create_dir_all(&dir).is_ok()
            && let Ok(bytes) = engine().precompile_module(LUA_WASM)
        {
            let tmp = path.with_extension(format!("tmp.{}", std::process::id()));
            if std::fs::write(&tmp, &bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &path);
            }
            if let Ok(m) = unsafe { Module::deserialize(engine(), &bytes) } {
                return m;
            }
        }
    }
    Module::new(engine(), LUA_WASM).expect("embedded lua.wasm")
}

#[cfg(feature = "lua")]
const LUA_EH_WAT: &[u8] = br#"(module
  (type $cb_t (func (param i32 i32 i32)))
  (table $cbs 1 funcref)
  (tag $lua_exn (param i32))
  (func (export "set_cb") (param $f funcref)
    (table.set $cbs (i32.const 0) (local.get $f)))
  (func (export "lua_throw") (param $lj i32)
    (throw $lua_exn (local.get $lj)))
  (func (export "lua_try") (param $L i32) (param $lj i32) (param $f i32) (param $ud i32)
    (local $caught i32)
    (block $done
      (local.set $caught
        (block $catch (result i32)
          (try_table (catch $lua_exn $catch)
            (call_indirect $cbs (type $cb_t) (local.get $L) (local.get $f) (local.get $ud) (i32.const 0)))
          (br $done)))
      (if (i32.ne (local.get $caught) (local.get $lj))
        (then (throw $lua_exn (local.get $caught))))))
)"#;

#[cfg(feature = "lua")]
static LUA_EH_MODULE: LazyLock<Module> = LazyLock::new(|| {
    let wasm = wat::parse_bytes(LUA_EH_WAT).expect("parse lua eh wat");
    Module::new(engine(), &wasm).expect("compile lua eh module")
});

#[cfg(feature = "lua")]
static LUA_MODULE: LazyLock<Module> = LazyLock::new(load_lua_module);

#[cfg(feature = "lua")]
static LUA_LINKER: LazyLock<Linker<LuaHostState>> = LazyLock::new(|| {
    let mut linker: Linker<LuaHostState> = Linker::new(engine());
    p1::add_to_linker_sync(&mut linker, |s| &mut s.wasi).expect("wasi p1 linker");
    link_effect(&mut linker, |s| &s.kernel, true).expect("walnut effect linker");
    linker
});

#[cfg(feature = "lua")]
struct LuaHostState {
    limits: StoreLimits,
    wasi: WasiP1Ctx,
    kernel: RefCell<Kernel>,
}

#[cfg(feature = "lua")]
unsafe impl Send for LuaHostState {}

#[cfg_attr(not(feature = "benchmark"), allow(dead_code))]
pub struct LuaRunMetrics {
    pub output: String,
    pub fuel_used: u64,
    pub peak_memory_bytes: usize,
    pub instantiate_ns: u64,
    pub exec_ns: u64,
}

#[cfg(feature = "lua")]
#[cfg_attr(not(feature = "benchmark"), allow(dead_code))]
pub fn warm_module() {
    LazyLock::force(&LUA_EH_MODULE);
    LazyLock::force(&LUA_MODULE);
    LazyLock::force(&LUA_LINKER);
}

#[cfg(not(feature = "lua"))]
#[cfg_attr(not(feature = "benchmark"), allow(dead_code))]
pub fn warm_module() {}

#[cfg(feature = "lua")]
pub fn run_lua_measured(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    code: &str,
    input_json: Option<&str>,
    replay_only: bool,
) -> Result<LuaRunMetrics> {
    let module = &*LUA_MODULE;
    let linker = &*LUA_LINKER;
    let kernel = Kernel::new(db, session, turn, owner, call_id, replay_only, DEFAULT_FUEL)?;
    let wasi = WasiCtxBuilder::new().build_p1();
    let state = LuaHostState {
        limits: StoreLimitsBuilder::new()
            .memory_size(DEFAULT_MEMORY.clamp(65_536, MAX_MEMORY))
            .table_elements(4096)
            .instances(4)
            .build(),
        wasi,
        kernel: RefCell::new(kernel),
    };
    let mut store = Store::new(engine(), state);
    store.limiter(|s| &mut s.limits);
    store.set_fuel(DEFAULT_FUEL)?;
    configure_deadline(&mut store, Duration::from_secs(30));

    let t_inst = Instant::now();
    let eh_instance = Instance::new(&mut store, &LUA_EH_MODULE, &[])
        .map_err(|e| format!("Lua EH instantiate failed: {e:#}"))?;
    let eh_try = eh_instance
        .get_export(&mut store, "lua_try")
        .ok_or("Lua EH missing lua_try")?;
    let eh_throw = eh_instance
        .get_export(&mut store, "lua_throw")
        .ok_or("Lua EH missing lua_throw")?;
    let mut inst_linker = linker.clone();
    inst_linker.define(&store, "walnut", "lua_try", eh_try)?;
    inst_linker.define(&store, "walnut", "lua_throw", eh_throw)?;
    let instance = inst_linker
        .instantiate(&mut store, module)
        .map_err(|e| format!("Lua WASM instantiate failed: {e:#}"))?;
    let call_pfunc = instance
        .get_func(&mut store, "call_pfunc")
        .ok_or("Lua WASM missing call_pfunc")?;
    let set_cb = eh_instance
        .get_typed_func::<Option<Func>, ()>(&mut store, "set_cb")
        .map_err(|_| "Lua EH missing set_cb")?;
    set_cb
        .call(&mut store, Some(call_pfunc))
        .map_err(|e| format!("Lua EH set_cb failed: {e:#}"))?;
    let instantiate_ns = t_inst.elapsed().as_nanos() as u64;

    let memory = instance
        .get_memory(&mut store, "memory")
        .ok_or("Lua WASM missing exported memory")?;
    let alloc = instance
        .get_typed_func::<i32, i32>(&mut store, "alloc")
        .map_err(|_| "Lua WASM missing alloc")?;
    let run = instance
        .get_typed_func::<(i32, i32), i64>(&mut store, "run")
        .map_err(|_| "Lua WASM missing run")?;

    let payload = match input_json {
        Some(inp) => format!(
            "{{\"code\":{},\"input\":{inp}}}",
            deser_json::to_string(code)?
        ),
        None => format!("{{\"code\":{}}}", deser_json::to_string(code)?),
    };

    let t_exec = Instant::now();
    let call_res = call_json_abi(
        &mut store,
        &instance,
        memory,
        alloc,
        run,
        payload.as_bytes(),
    );
    let exec_ns = t_exec.elapsed().as_nanos() as u64;
    let fuel_used = DEFAULT_FUEL.saturating_sub(store.get_fuel().unwrap_or(0));
    let peak_memory_bytes = memory.data_size(&store);

    match call_res {
        Ok(output) => Ok(LuaRunMetrics {
            output,
            fuel_used,
            peak_memory_bytes,
            instantiate_ns,
            exec_ns,
        }),
        Err(err) => {
            if let (Ok(ptr_fn), Ok(len_fn)) = (
                instance.get_typed_func::<(), i32>(&mut store, "last_error_ptr"),
                instance.get_typed_func::<(), i32>(&mut store, "last_error_len"),
            ) && let (Ok(ptr), Ok(len)) =
                (ptr_fn.call(&mut store, ()), len_fn.call(&mut store, ()))
                && len > 0
                && ptr >= 0
            {
                let mut buf = vec![0u8; len as usize];
                if memory.read(&store, ptr as usize, &mut buf).is_ok()
                    && let Ok(msg) = String::from_utf8(buf)
                {
                    return Err(msg.into());
                }
            }
            Err(err)
        }
    }
}

#[cfg(not(feature = "lua"))]
pub fn run_lua_measured(
    _db: &mut Connection,
    _session: &str,
    _turn: i64,
    _owner: &str,
    _call_id: &str,
    _code: &str,
    _input_json: Option<&str>,
    _replay_only: bool,
) -> Result<LuaRunMetrics> {
    Err("walnut was built without the lua feature".into())
}

pub fn run_lua(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    code: &str,
    input_json: Option<&str>,
    replay_only: bool,
) -> Result<String> {
    Ok(run_lua_measured(
        db,
        session,
        turn,
        owner,
        call_id,
        code,
        input_json,
        replay_only,
    )?
    .output)
}

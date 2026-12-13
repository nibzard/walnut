import ctypes as c
import errno
import os
import platform
import resource
import sys
from pathlib import Path


def restrict(source, state, binary=None):
    if sys.platform != "linux" or platform.machine() not in ("x86_64", "aarch64"):
        raise RuntimeError("requires Linux x86_64 or aarch64")
    libc = c.CDLL(None, use_errno=True)
    sec = c.CDLL("libseccomp.so.2")
    if libc.syscall(444, 0, 0, 1) < 3:
        raise RuntimeError("requires Landlock ABI 3 or newer")
    rights = (1 << 15) - 1
    rules = libc.syscall(444, c.byref(c.c_uint64(rights)), 8, 0)
    if rules < 0:
        raise OSError(c.get_errno(), "Landlock ruleset")

    class Rule(c.Structure):
        _pack_ = 1
        _fields_ = [("rights", c.c_uint64), ("fd", c.c_int)]

    def allow(path, mask):
        fd = os.open(path, os.O_PATH | os.O_CLOEXEC)
        try:
            if libc.syscall(445, rules, 1, c.byref(Rule(mask, fd)), 0):
                raise OSError(c.get_errno(), str(path))
        finally:
            os.close(fd)

    if binary:
        allow(binary, 5)
    allow(source, 12)
    allow(state, rights & ~1)
    allow(Path(sys.executable).resolve(), 5)
    if (Path(sys.prefix) / "pyvenv.cfg").exists():
        allow(Path(sys.prefix) / "pyvenv.cfg", 4)
    for folder in (
        Path(sys.base_prefix) / "lib",
        Path(sys.prefix) / "lib",
        Path("/usr/lib"),
    ):
        allow(folder, 12)
    for path in (
        "/etc/mime.types",
        "/etc/ld.so.cache",
        "/dev/urandom",
        "/etc/localtime",
    ):
        if Path(path).exists():
            allow(path, 4)
    for path in ("/lib64/ld-linux-x86-64.so.2", "/lib/ld-linux-aarch64.so.1"):
        if Path(path).exists():
            allow(path, 5)
    if libc.prctl(38, 1, 0, 0, 0) or libc.syscall(446, rules, 0):
        raise OSError(c.get_errno(), "Landlock enforcement")
    os.close(rules)
    sec.seccomp_init.restype = c.c_void_p
    ctx = c.c_void_p(sec.seccomp_init(0x7FFF0000))
    if not ctx:
        raise RuntimeError("seccomp initialization failed")
    for name in [
        "socket",
        "connect",
        "bind",
        "listen",
        "accept",
        "accept4",
        "ptrace",
        "process_vm_readv",
        "process_vm_writev",
        "pidfd_getfd",
        "io_uring_setup",
        "mount",
        "unshare",
        "setns",
        "bpf",
        "open_by_handle_at",
    ]:
        number = sec.seccomp_syscall_resolve_name(name.encode())
        if number >= 0 and sec.seccomp_rule_add(ctx, 0x50000 | errno.EPERM, number, 0):
            raise RuntimeError("seccomp rule failed")
    if sec.seccomp_load(ctx):
        raise RuntimeError("seccomp enforcement failed")
    sec.seccomp_release(ctx)
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    resource.setrlimit(resource.RLIMIT_FSIZE, (128 << 20,) * 2)
    resource.setrlimit(resource.RLIMIT_AS, (2 << 30,) * 2)

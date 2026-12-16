import re
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
LINE = re.compile(r'(\d+)/(\d+) checks passed')


def run(name, binary):
    start = time.time()
    try:
        proc = subprocess.run([sys.executable, str(ROOT / 'benchmark' / 'guide' / f'{name}.py'), binary], cwd=str(ROOT),
                              stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=1200)
        code, out, err = proc.returncode, proc.stdout, proc.stderr
    except subprocess.TimeoutExpired as error:
        code = 'timeout'
        out, err = error.stdout or '', error.stderr or ''
    counts = LINE.findall(out)
    if counts:
        passed, total = int(counts[-1][0]), int(counts[-1][1])
    else:
        passed = sum(line.startswith('[PASS]') for line in out.splitlines())
        total = passed + sum(line.startswith('[FAIL]') for line in out.splitlines())
    clean = code == 0 and bool(counts) and passed == total
    print(f'{name}: {passed}/{total} checks passed ({time.time() - start:.0f} s)' + ('' if clean else f' :: exit status {code}'))
    if not clean:
        for line in out.splitlines():
            if line.startswith('[FAIL]'):
                print('   ', line[:600])
        if not counts:
            for line in (err.strip() or out.strip()).splitlines()[-25:]:
                print('   ', line[:300])
    return passed, total, clean


def main():
    binary = str(Path(sys.argv[1]).resolve(strict=True))
    passed = total = 0
    clean = True
    for number in range(1, 8):
        one, many, ok = run(f's{number}', binary)
        passed, total, clean = passed + one, total + many, clean and ok
    print(f'{passed}/{total} checks passed')
    sys.exit(0 if clean else 1)


if __name__ == '__main__':
    main()

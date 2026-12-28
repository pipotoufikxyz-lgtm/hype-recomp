"""Where things are: the original program file, the compilers and the folder for generated files."""
import functools, glob, hashlib, os, shutil, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
BUILD = ROOT + r"\build"
os.makedirs(BUILD, exist_ok=True)

# The addresses in functions.txt, hooks.txt and the Rust part belong to exactly this file.
SHA256 = "ed105a423f6e1bcf0460aa8f7357e2bae3783ca8aadfff8ef8a13b93d967d97d"
# A folder with llvm-mingw (https://github.com/mstorsjo/llvm-mingw) replaces LLVM and Visual Studio. The launcher uses it.
MINGW = os.environ.get("LLVM_MINGW", "")
CFLAGS = ["-w", "-fno-strict-aliasing", "-ffp-contract=off"] + (
    ["--target=i686-w64-mingw32", "-c", "-Os", "-march=pentium4", "-mfpmath=sse", "-fms-extensions", "-fasm-blocks", "-fno-stack-protector", "-I" + HERE + r"\runtime", "-I" + BUILD] if MINGW else
    ["--target=i686-pc-windows-msvc", "/nologo", "/c", "/O1", "/MT", "/arch:SSE2", "/I" + HERE + r"\runtime", "/I" + BUILD])


@functools.lru_cache(None)
def original():
    p = ROOT + r"\original\MaiDFXvr_bleu.exe"
    if not os.path.exists(p): sys.exit("Missing: " + p + "\nSee \"What you need\" in README.md.")
    h = hashlib.sha256(open(p, "rb").read()).hexdigest()
    if h != SHA256: sys.exit("This is a different version of MaiDFXvr_bleu.exe.\n  needed %s\n  found  %s" % (SHA256, h))
    return p


@functools.lru_cache(None)
def visual_studio():
    w = os.path.expandvars(r"%ProgramFiles(x86)%\Microsoft Visual Studio\Installer\vswhere.exe")
    if os.path.exists(w):
        r = subprocess.run([w, "-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"],
                           capture_output=True, text=True).stdout.strip()
        if r: return r.splitlines()[0]
    sys.exit("Visual Studio's C++ build tools were not found.")


@functools.lru_cache(None)
def msvc():
    """The environment for 32-bit programs, so that the headers and libraries are found."""
    if MINGW: return dict(os.environ, PATH=MINGW + r"\bin;" + os.environ["PATH"])
    r = subprocess.run('"%s" x86 >nul && set' % (visual_studio() + r"\VC\Auxiliary\Build\vcvarsall.bat"), shell=True, capture_output=True, text=True)
    env = dict(l.split("=", 1) for l in r.stdout.splitlines() if "=" in l)
    if "LIB" not in {k.upper() for k in env}: sys.exit("vcvarsall.bat failed: " + r.stderr.strip())
    return env


@functools.lru_cache(None)
def llvm(tool):
    """clang, clang-cl or lld-link: from LLVM_BIN, the usual folder, PATH, or the copy inside Visual Studio."""
    if MINGW: return MINGW + r"\bin\%s.exe" % {"clang-cl": "clang"}.get(tool, tool)
    dirs = [os.environ.get("LLVM_BIN", ""), os.path.expandvars(r"%ProgramFiles%\LLVM\bin")]
    for d in dirs:
        if d and os.path.exists(d + "\\" + tool + ".exe"): return d + "\\" + tool + ".exe"
    p = shutil.which(tool) or next(iter(glob.glob(visual_studio() + r"\VC\Tools\Llvm\bin\%s.exe" % tool)), None)
    if not p: sys.exit(tool + ".exe was not found. Install LLVM, or set LLVM_BIN to its bin folder.")
    return p


def to(obj):
    """The option that names the output file."""
    return ["-o", obj] if MINGW else ["/Fo" + obj]


if __name__ == "__main__":
    print("original  ", original())
    print("libraries ", visual_studio(), "ok" if msvc() else "")
    for t in ("clang", "clang-cl", "lld-link"): print("%-10s" % t, llvm(t))

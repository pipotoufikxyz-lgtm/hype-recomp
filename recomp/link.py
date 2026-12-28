"""Turn the generated C plus runtime.c into a runnable program. Run after translate.py."""
import json, subprocess, os, glob, sys, time
import pefile, paths
d = paths.BUILD
exe = paths.original()
out = paths.ROOT + "\\game\\" + (sys.argv[1] if len(sys.argv) > 1 else "Hype_recomp.exe")
D = json.load(open(d + r"\discovery.json"))
ins = {int(a): v[0] for a, v in D["ins"].items()}
funcs = sorted(D["funcs"])
T0, T1 = D["text"]
data = open(exe, "rb").read()
pe = pefile.PE(exe)
img = bytes(pe.get_memory_mapped_image())

# bytes that are instructions; everything else in the code section is lookup data and must survive
code = bytearray(T1 - T0)
for a, n in ins.items():
    for i in range(a - T0, min(a - T0 + n, len(code))): code[i] = 1
spans, i = [], 0
while i < len(code):
    if not code[i]:
        i += 1
        continue
    j = i
    while j < len(code) and code[j]: j += 1
    spans.append((T0 + i, j - i))
    i = j
starts = set(funcs)


def room(a):
    """True when a 5-byte jump fits without touching another entry or lookup data."""
    for k in range(a, a + 5):
        if k >= T1 or (k > a and k in starts): return 0
        if not code[k - T0] and img[k - 0x400000] not in (0x90, 0xcc): return 0
    return 1


R = [(a, room(a)) for a in funcs]
h = 2166136261
for b in data: h = ((h ^ b) * 16777619) & 0xffffffff
open(d + r"\image.h", "w").write(
    "#define T0 0x%xu\n#define T1 0x%xu\n#define GUEST_ENTRY 0x%xu\n#define GUEST_SIZE %du\n#define GUEST_HASH 0x%xu\n"
    '#define GUEST_FILE "MaiDFXvr_bleu.exe"\n#define HOSTCODE 0x%xu\n' % (T0, T1, 0x400000 + pe.OPTIONAL_HEADER.AddressOfEntryPoint, len(data), h, 0x400000 + pe.OPTIONAL_HEADER.SizeOfImage))
open(d + r"\tables.c", "w").write(
    '#include "rt.h"\ntypedef struct{u32 a;FN f;u32 room;}ENTRY;typedef struct{u32 a,n;}SPAN;\nconst ENTRY entries[]={'
    + ",\n".join("{0x%xu,f_%x,%d}" % (a, a, r) for a, r in R) + "};const int n_entries=%d;\nconst SPAN spans[]={" % len(R)
    + ",".join("{0x%xu,%du}" % s for s in spans) + "};const int n_spans=%d;\n" % len(spans))
size = pe.OPTIONAL_HEADER.SizeOfImage - 0x1000
open(d + r"\guest.s", "w").write('  .section .text,"xr"\n  .p2align 4\n  .globl _guest\n_guest:\n  .zero 0x%x\n' % size)
print("entries %d, without room for a jump %d, instruction spans %d" % (len(R), sum(not r for _, r in R), len(spans)))
imp = {(e.dll.decode().lower(), i.name.decode()) for e in pe.DIRECTORY_ENTRY_IMPORT for i in e.imports if i.name}
print("imports that manipulate the caller's frame:", [n for _, n in imp if n in ("_EH_prolog", "_chkstk", "_alloca_probe", "_setjmp3", "_CxxThrowException", "__CxxFrameHandler", "_except_handler3", "_global_unwind2", "_local_unwind2")])

env = paths.msvc()


def step(c):
    r = subprocess.run(c, cwd=d, env=env, capture_output=True, text=True)
    t = (r.stdout + r.stderr).strip()
    if t: print(t[:3000])
    if r.returncode:
        print("failed:", os.path.basename(c[0]), c[-1])
        sys.exit(1)


t = time.time()
step([paths.llvm("clang"), "--target=i686-pc-windows-msvc", "-c", "guest.s", "-o", "guest.obj"])
step([paths.llvm("clang-cl")] + paths.CFLAGS + [paths.HERE + r"\runtime\runtime.c"] + paths.to("runtime.obj"))
step([paths.llvm("clang-cl")] + paths.CFLAGS + ["tables.c"] + paths.to("tables.obj"))
objs = ["guest.obj", "runtime.obj", "tables.obj"] + sorted(os.path.basename(x) for x in glob.glob(d + r"\gen_*.obj"))
if paths.MINGW:
    # guest.obj has to come first: the original program's addresses start right behind the headers
    step([paths.llvm("clang"), "--target=i686-w64-mingw32", "-nostartfiles", "-static", "-mwindows", "-o", out, objs[0], paths.MINGW + r"\i686-w64-mingw32\lib\crt2.o"] + objs[1:]
         + [y for x in ("--image-base=0x400000", "--disable-dynamicbase", "--disable-nxcompat", "--stack=0x800000", "-Xlink=/section:.text,ERW", "-Xlink=/fixed", "-Map=" + os.path.basename(out)[:-4] + ".map") for y in ("-Xlinker", x)]
         + ["-lole32", "-luuid", "-lwinmm", "-luser32", "-lgdi32", "-ladvapi32"])
else: step([paths.llvm("lld-link"), "/nologo", "/out:" + out, "/map:" + d + "\\" + os.path.basename(out)[:-4] + ".map", "/base:0x400000", "/fixed", "/subsystem:windows",
      "/section:.text,ERW", "/safeseh:no", "/nxcompat:no", "/dynamicbase:no", "/stack:0x800000", "/opt:noref", "/opt:noicf"] + objs)
print("linked in %.0f s: %s, %.1f MB" % (time.time() - t, out, os.path.getsize(out) / 1e6))


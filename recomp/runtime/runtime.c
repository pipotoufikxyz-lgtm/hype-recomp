/* Runtime for the statically recompiled program.
   Contains no game code or data: both come from the user's own executable, which is read at startup.
   Guest addresses equal host addresses, so data pointers can be passed to Windows unchanged. */
#define COBJMACROS
#include "rt.h"
#include <mmdeviceapi.h>
#include <audiopolicy.h>
#include <endpointvolume.h>
#pragma comment(lib, "ole32.lib")
const GUID CLSID_MMDeviceEnumerator = {0xBCDE0395,0xE52F,0x467C,{0x8E,0x3D,0xC4,0x57,0x92,0x91,0x69,0x2E}};
const GUID IID_IMMDeviceEnumerator = {0xA95664D2,0x9614,0x4F35,{0xA7,0x46,0xDE,0x8D,0xB6,0x36,0x17,0xE6}};
const GUID IID_IAudioSessionManager2 = {0x77AA99A0,0x1BD6,0x484F,{0x8B,0xC7,0x2C,0x65,0x4C,0x9A,0x9B,0x6F}};
const GUID IID_IAudioSessionControl2 = {0xBFB7FF88,0x7239,0x4FC9,{0x8F,0xA2,0x07,0xC9,0x50,0xBE,0x9C,0x6D}};
const GUID IID_ISimpleAudioVolume = {0x87CE5498,0x68D6,0x44E5,{0x92,0x15,0x6D,0xA4,0x7E,0xF8,0x83,0xD8}};
const GUID IID_IAudioMeterInformation = {0xC02216F6,0x8C67,0x4B5B,{0x9D,0x00,0xD0,0x08,0xE7,0x3E,0x00,0x64}};
typedef struct { struct { HRESULT (WINAPI* QueryInterface)(void*, REFIID, void**); ULONG (WINAPI* AddRef)(void*); ULONG (WINAPI* Release)(void*); HRESULT (WINAPI* GetPeakValue)(void*, float*); }* lpVtbl; } METER; /* IAudioMeterInformation; not every SDK declares it for C */
#include <stdio.h>
#include <stdlib.h>
#include <stddef.h>
#include <string.h>
#include <malloc.h>
#include "image.h" /* generated: T0, T1, GUEST_ENTRY, GUEST_SIZE, GUEST_HASH, GUEST_FILE */
#pragma comment(lib, "user32.lib")
#pragma comment(lib, "winmm.lib")

typedef struct { u32 a; FN f; u32 room; } ENTRY;
typedef struct { u32 a, n; } SPAN;
extern const ENTRY entries[]; extern const int n_entries;
extern const SPAN spans[]; extern const int n_spans;
extern u8 guest[];

_Static_assert(offsetof(CPU, esp) == 16 && offsetof(CPU, edi) == 28 && offsetof(CPU, hsp) == 32 &&
               offsetof(CPU, tgt) == 36 && offsetof(CPU, hfl) == 40 && offsetof(CPU, hf) == 48, "layout used by assembly");

static int* slot;      /* guest code offset -> entry index + 1 */
static u8* stubs;      /* 10 bytes per entry: push index; jmp enter_common */
static DWORD tls; static void* main_cpu; static int testing;
static u32 tlsoff;
static FILE* logf_;

static IMAGE_IMPORT_DESCRIPTOR* import_dir;
static void note(const char* f, ...) {
    va_list v;
    if (!logf_) return;
    va_start(v, f); vfprintf(logf_, f, v); va_end(v);
    fputc('\n', logf_); fflush(logf_);
}
static void recent_calls_fwd(void);
static void die(const char* m) {
    note("STOP: %s", m);
    recent_calls_fwd(); 
    if (GetEnvironmentVariableA("HYPE_QUIET", 0, 0)) TerminateProcess(GetCurrentProcess(), 1);
    MessageBoxA(0, m, "Recompiled game", MB_ICONERROR | MB_SETFOREGROUND);
    TerminateProcess(GetCurrentProcess(), 1);
}
static struct { u32 t, r, eax, tid; } ring[256]; static volatile LONG ringn;
static const char* import_name(u32 t) { /* look the address up in the game's own import table */
    IMAGE_IMPORT_DESCRIPTOR* d = import_dir;
    for (; d && d->Name; d++) {
        u32 *nm = (u32*)(0x400000 + (d->OriginalFirstThunk ? d->OriginalFirstThunk : d->FirstThunk)), *at = (u32*)(0x400000 + d->FirstThunk);
        static char b[64];
        for (; *nm; nm++, at++) if (*at == t) { if (*nm & 0x80000000u) { sprintf(b, "%s #%u", (char*)0x400000 + d->Name, *nm & 0xffff); return b; } return (char*)0x400000 + *nm + 2; }
    }
    return 0;
}
static void where(const char* w, u32 a) {
    HMODULE m = 0; char p[MAX_PATH] = "?";
    if (a >= T0 && a < T1) { note("%s %08x (game)", w, a); return; }
    GetModuleHandleExA(6, (LPCSTR)a, &m); if (m) GetModuleFileNameA(m, p, MAX_PATH);
    note("%s %08x %s+%x", w, a, strrchr(p, '\\') ? strrchr(p, '\\') + 1 : p, m ? a - (u32)m : 0);
}
static void recent_calls(int n) {
    int i; const char* q;
    for (i = ringn - n < 0 ? 0 : ringn - n; i < ringn; i++) { q = import_name(ring[i & 255].t);
        if (q) note("  call %s from %08x gave %08x (thread %u)", q, ring[i & 255].r, ring[i & 255].eax, ring[i & 255].tid);
        else { char w[64]; sprintf(w, "  call from %08x gave %08x to", ring[i & 255].r, ring[i & 255].eax); where(w, ring[i & 255].t); } }
}
static void dump_requested(void) { /* HYPE_DUMP=714b34:80,... for debugging */
    char b[512], *q = b; u32 a, n, i; 
    if (!GetEnvironmentVariableA("HYPE_DUMP", b, sizeof b)) return;
    while (sscanf(q, "%x:%x", &a, &n) == 2) {
        for (i = 0; i < n; i += 16) if (!IsBadReadPtr((void*)(a + i), 16)) note("  mem %08x: %08x %08x %08x %08x  %.16s", a + i, M32(a + i), M32(a + i + 4), M32(a + i + 8), M32(a + i + 12), M8(a + i) >= 32 && M8(a + i) < 127 ? (char*)(a + i) : "");
        q = strchr(q, ','); if (!q) break; q++;
    }
}
static void guest_trace(u32 sp) {
    int n = 0; u32 a;
    for (a = sp & ~3u; n < 24 && a < sp + 0x1000 && !IsBadReadPtr((void*)a, 4); a += 4) {
        u32 v = M32(a);
        if (v > T0 && v < T1) { note("  guest stack %08x: %08x", a, v); n++; }
    }
}
static void recent_calls_fwd(void) { recent_calls(60); dump_requested(); }
void trap(CPU* c, u32 a) {
    char b[160];
    note("trap at %08x eax %08x ecx %08x edx %08x esp %08x", a, c->eax, c->ecx, c->edx, c->esp);
    guest_trace(c->esp);
    sprintf(b, "Recompiled code reached an unsupported point at %08x. Details are in recomp.log.", a);
    die(b);
}

/* ---- arithmetic helpers ---- */
double x_sin(double v) { __asm { fld v
    fsin
    fstp v } return v; }
double x_cos(double v) { __asm { fld v
    fcos
    fstp v } return v; }
double x_tan(double v) { double o; __asm { fld v
    fptan
    fstp o
    fstp v } return v; }
double x_atan(double y, double x) { __asm { fld y
    fld x
    fpatan
    fstp y } return y; }
double x_yl2x(double y, double x) { __asm { fld y
    fld x
    fyl2x
    fstp y } return y; }
double x_2xm1(double v) { __asm { fld v
    f2xm1
    fstp v } return v; }
double x_scale(double v, double s) { return ldexp(v, (int)trunc(s)); }
double ld80(u32 a) { double v; __asm { mov eax, a
    fld tbyte ptr [eax]
    fstp v } return v; }
void st80(u32 a, double v) { __asm { mov eax, a
    fld v
    fstp tbyte ptr [eax] } }
double rnd(CPU* c, double v) {
    switch ((c->cw >> 10) & 3) { case 1: return floor(v); case 2: return ceil(v); case 3: return trunc(v); }
    return nearbyint(v);
}
i32 toi32(CPU* c, double v) { v = rnd(c, v); return v >= -2147483648.0 && v <= 2147483647.0 ? (i32)v : (i32)0x80000000; }
i16 toi16(CPU* c, double v) { v = rnd(c, v); return v >= -32768.0 && v <= 32767.0 ? (i16)v : (i16)0x8000; }
i64 toi64(CPU* c, double v) { v = rnd(c, v); return v >= -9223372036854775808.0 && v < 9223372036854775808.0 ? (i64)v : (i64)0x8000000000000000ull; }
static void de(void) { RaiseException(EXCEPTION_INT_DIVIDE_BY_ZERO, 0, 0, 0); }
void div32(CPU* c, u32* a, u32* d, u32 y) { u64 n = ((u64)*d << 32) | *a, q; if (!y) { de(); return; } q = n / y; if (q >> 32) de(); *a = (u32)q; *d = (u32)(n % y); }
void idiv32(CPU* c, u32* a, u32* d, u32 y) { i64 n = (i64)(((u64)*d << 32) | *a), q; if (!y || (n == INT64_MIN && y == ~0u)) { de(); return; } q = n / (i32)y; if (q != (i32)q) de(); *a = (u32)q; *d = (u32)(n % (i32)y); }
void div16(CPU* c, u32* a, u32* d, u32 y) { u32 n = (*d << 16) | (u16)*a, q; if (!y) { de(); return; } q = n / y; *a = (*a & 0xffff0000u) | (u16)q; *d = (*d & 0xffff0000u) | (n % y); }
void idiv16(CPU* c, u32* a, u32* d, u32 y) { i64 n = (i32)((*d << 16) | (u16)*a), q; if (!y) { de(); return; } q = n / (i16)y; *a = (*a & 0xffff0000u) | (u16)q; *d = (*d & 0xffff0000u) | (u16)(n % (i16)y); }
void div8(CPU* c, u32* a, u32* d, u32 y) { u32 n = (u16)*a, q; if (!y) { de(); return; } q = n / y; *a = (*a & 0xffff0000u) | (u8)q | ((n % y) << 8); }
void idiv8(CPU* c, u32* a, u32* d, u32 y) { i32 n = (i16)*a, q; if (!y) { de(); return; } q = n / (i8)y; *a = (*a & 0xffff0000u) | (u8)q | ((u32)(u8)(n % (i8)y) << 8); }

/* ---- guest to Windows ---- */
static __declspec(naked) void host_call(CPU* c, u32 target) {
    __asm {
        push ebp
        push ebx
        push esi
        push edi
        mov ebx, [esp + 20]
        mov eax, [esp + 24]
        push dword ptr [ebx + 32]
        mov [ebx + 32], esp
        mov [ebx + 36], eax
        mov eax, [ebx]
        mov ecx, [ebx + 4]
        mov edx, [ebx + 8]
        mov ebp, [ebx + 20]
        mov esi, [ebx + 24]
        mov edi, [ebx + 28]
        mov esp, [ebx + 16]
        add esp, 4
        call dword ptr [ebx + 36]
        mov [ebx], eax
        mov [ebx + 4], ecx
        mov [ebx + 8], edx
        mov [ebx + 16], esp
        mov esp, [ebx + 32]
        pop dword ptr [ebx + 32]
        cld
        mov dword ptr [ebx + 40], 0
        fnstsw ax
        and eax, 0x3800
        jz none
        mov dword ptr [ebx + 40], 1
        fstp qword ptr [ebx + 48]
    none:
        pop edi
        pop esi
        pop ebx
        pop ebp
        ret
    }
}
static u32 exit_fn, di_lo, di_hi; static int n_keys; static int test_input(CPU*, u32); static void (*modern_keys)(u8*);
static struct { u32 t, r, n; double ms; } prof[512]; static int profiling; static double qpc_ms(void); static const char* import_name(u32);
static void prof_add(u32 t, u32 r, double ms) { u32 i = ((t >> 2) * 31 + r) & 511, k; for (k = 0; k < 512; k++, i = (i + 1) & 511) { if (!prof[i].t) { prof[i].t = t; prof[i].r = r; } if (prof[i].t == t && prof[i].r == r) { prof[i].n++; prof[i].ms += ms; return; } } }
static void prof_report(int frames_) { int k, i, b; for (k = 0; k < 6; k++) { for (b = i = 0; i < 512; i++) if (prof[i].ms > prof[b].ms) b = i; if (prof[b].ms > 1) note("    %.2f ms per frame in %s from %08x, %.1f calls", prof[b].ms / frames_, import_name(prof[b].t) ? import_name(prof[b].t) : "?", prof[b].r, (double)prof[b].n / frames_); prof[b].ms = 0; } memset(prof, 0, sizeof prof); }
static void to_host(CPU* c, u32 t) {
    double t0 = profiling && TlsGetValue(tls) == main_cpu ? qpc_ms() : 0; u32 r0 = M32(c->esp);

    int i = (InterlockedIncrement(&ringn) - 1) & 255;
    ring[i].t = t; ring[i].r = M32(c->esp); ring[i].eax = 0xBAADF00D; ring[i].tid = GetCurrentThreadId();
    if (t == exit_fn) { note("the game asked to exit, from %08x", M32(c->esp)); guest_trace(c->esp); if (testing) recent_calls_fwd(); }
    if (t - di_lo < di_hi - di_lo) {
        u32 dev = M32(c->esp + 4), n = M32(c->esp + 8), out = M32(c->esp + 12); int keys = modern_keys && n == 256 && !IsBadReadPtr((void*)dev, 4) && !IsBadReadPtr((void*)M32(dev), 0x28) && t == M32(M32(dev) + 0x24);
        if (n_keys && test_input(c, t)) { if (keys) modern_keys((u8*)out); return; }
        host_call(c, t);
        if (keys && !c->eax) modern_keys((u8*)out); /* the gamepad's buttons act as keys */
    } else
    host_call(c, t);
    ring[i].eax = c->eax;
    if (t0) prof_add(t, r0, qpc_ms() - t0);
    if (c->hfl) { PUSH(c->hf); }
}

/* ---- setjmp and longjmp ---- */
typedef struct { void* jb[8]; CPU s; u32 seh, key, used; } SJ;
static SJ sjs[512];
static SJ* sj_find(u32 key) {
    int i, e = -1;
    for (i = 0; i < 512; i++) { if (sjs[i].used && sjs[i].key == key) return &sjs[i]; if (!sjs[i].used && e < 0) e = i; }
    if (e < 0) die("Too many saved jump points.");
    sjs[e].used = 1; sjs[e].key = key;
    return &sjs[e];
}
void* sj_new(CPU* c) {
    SJ* s = sj_find(M32(c->esp + 4));
    c->esp += 4; c->eax = 0;
    s->s = *c; s->seh = M32(c->fs);
    return s->jb;
}
void sj_back(CPU* c) { }
static __declspec(noinline) void do_longjmp(CPU* c) {
    SJ* s = sj_find(M32(c->esp + 4));
    u32 v = M32(c->esp + 8);
    *c = s->s; c->eax = v ? v : 1; M32(c->fs) = s->seh;
    __builtin_longjmp(s->jb, 1);
}

/* ---- replaced imports ---- */
static u32 real_swap, real_open;
static HWND game_wnd;
static void s_ftol(CPU* c) { double v = trunc(ST(0)); i64 r = v >= -9223372036854775808.0 && v < 9223372036854775808.0 ? (i64)v : (i64)0x8000000000000000ull; POP(); c->eax = (u32)r; c->edx = (u32)((u64)r >> 32); c->esp += 4; }
static void s_cipow(CPU* c) { double r = pow(ST(1), ST(0)); POP(); ST(0) = r; c->esp += 4; }
static void s_ciacos(CPU* c) { ST(0) = acos(ST(0)); c->esp += 4; }
static void s_longjmp(CPU* c) { do_longjmp(c); }

/* ---- hype_modern.dll: new renderer, widescreen, gamepad and so on, written in Rust (recomp/modern) ---- */
typedef struct { u32 a; FN orig; FN* now; } HOOK; extern const HOOK hooks[]; extern const int n_hooks;
static volatile LONG in_picture; static struct { u32 size; void (*icall)(CPU*, u32); const HOOK* hooks; int n_hooks; void (*log)(const char*); const char* ini; int testing; const u32* frames; volatile LONG* busy; } api;
static HMODULE modern; static u32 (*modern_glide)(const char*); static void (*modern_shot)(const char*); static char ini_path[MAX_PATH]; static u32 frames;
static void modern_log(const char* s) { note("%.700s", s); }
static void start_modern(void) {
    char p[MAX_PATH]; int (*go)(void*);
    if (GetEnvironmentVariableA("HYPE_OLD", 0, 0)) return; /* test mode: compare with the original drawing path */
    GetModuleFileNameA(0, p, MAX_PATH); strcpy(strrchr(p, '\\') + 1, "hype_modern.dll");
    if (!(modern = LoadLibraryA(p))) { note("hype_modern.dll not loaded, error %lu; using glide3x.dll", GetLastError()); return; }
    go = (void*)GetProcAddress(modern, "modern_start"); modern_glide = (void*)GetProcAddress(modern, "modern_glide"); modern_shot = (void*)GetProcAddress(modern, "modern_shot"); modern_keys = (void*)GetProcAddress(modern, "modern_keys");
    api.size = sizeof api; api.icall = icall; api.hooks = hooks; api.n_hooks = n_hooks; api.log = modern_log; api.ini = ini_path; api.testing = testing; api.frames = &frames; api.busy = &in_picture;
    if (!go || !modern_glide || !go(&api)) die("hype_modern.dll does not belong to this version of the game program.");
}
static void* glide_fn(const char* n) { return modern ? (void*)modern_glide(n) : (void*)GetProcAddress(GetModuleHandleA("glide3x.dll"), n); }

/* Even 60 fps. The game's logic assumes frames of at least 16 ms, so it must not run faster. */
static double qpc_ms(void) { static double k; LARGE_INTEGER v; if (!k) { QueryPerformanceFrequency(&v); k = 1000.0 / (double)v.QuadPart; } QueryPerformanceCounter(&v); return (double)v.QuadPart * k; }
static void wait_until(double t) {
    static HANDLE h; double d;
    if (!h) { h = CreateWaitableTimerExA(0, 0, 2 /* high resolution */, TIMER_ALL_ACCESS); if (!h) h = CreateWaitableTimerA(0, 0, 0); }
    while ((d = t - qpc_ms()) > 0.05) {
        LARGE_INTEGER q; q.QuadPart = -(LONGLONG)((d > 0.6 ? d - 0.5 : d) * 10000.0);
        if (d > 0.6 && h && SetWaitableTimer(h, &q, 0, 0, 0, 0)) WaitForSingleObject(h, 100); else YieldProcessor();
    }
}
static void place_window(void) { /* a borderless window as large as the screen belongs in its corner, covering the taskbar */
    RECT r; MONITORINFO m; m.cbSize = sizeof m;
    if (!game_wnd || !GetWindowRect(game_wnd, &r) || !GetMonitorInfoA(MonitorFromWindow(game_wnd, MONITOR_DEFAULTTOPRIMARY), &m)) return;
    if (r.right - r.left == m.rcMonitor.right - m.rcMonitor.left && r.bottom - r.top == m.rcMonitor.bottom - m.rcMonitor.top && (r.left != m.rcMonitor.left || r.top != m.rcMonitor.top)) {
        SetWindowPos(game_wnd, HWND_TOP, m.rcMonitor.left, m.rcMonitor.top, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        note("window moved from %ld,%ld to the screen corner", r.left, r.top);
    }
}
static void s_open(CPU* c) { u32 w = M32(c->esp + 4); to_host(c, real_open); if (w) game_wnd = (HWND)w; note("display opened, window %08x, result %08x", w, c->eax); if (!modern) place_window(); }
static HANDLE game_thread;
static int unpaced, rate = 60; static char first_level[40], start_level[40];
static void test_frame(void); static struct { u32 at, fn, arg; } calls[4]; static int n_calls;
static void s_swap(CPU* c) {
    static double due, t_work, t_wait, t_swap, last, worst; double a, b, d;
    if (!game_thread) DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &game_thread, 0, FALSE, DUPLICATE_SAME_ACCESS);
    frames++; main_cpu = c; in_picture = 0;
    if (start_level[0] && frames == 200) { CPU keep = *c; strcpy((char*)0x754935, start_level); c->esp -= 4; M32(c->esp) = 0xDEAD0002u; icall(c, 0x40d600); *c = keep; } /* test mode: enter a level directly */
    if (first_level[0] && frames == 30) strcpy((char*)0x754629, first_level); /* test mode: New Game starts here */
    { int i; for (i = 0; i < n_calls; i++) if (frames == calls[i].at) { CPU keep = *c; note("test: calling %x(%x)", calls[i].fn, calls[i].arg); c->esp -= 4; M32(c->esp) = calls[i].arg; c->esp -= 4; M32(c->esp) = 0xDEAD0005u; icall(c, calls[i].fn); *c = keep; } } /* test mode */
    test_frame();
    if (modern) { ((void (WINAPI*)(int))real_swap)(0); c->esp += 8; if (profiling && frames % 300 == 0) prof_report(300); return; }
    a = qpc_ms();
    if (due && !unpaced) wait_until(due);
    b = qpc_ms();
    due = (b - due > 8 ? b : due) + 1000.0 / rate;
    if (!unpaced) M32(c->esp + 4) = 0; /* our own timing replaces the driver's refresh wait */
    to_host(c, real_swap);
    d = qpc_ms();
    if (last) { t_work += a - last; if (d - last > worst) worst = d - last; }
    t_wait += b - a; t_swap += d - b; last = d;
    if (frames % 60 == 0) place_window();
    if (frames % 300 == 0) { note("frame %u: work %.1f ms, wait %.1f, swap %.1f, longest frame %.1f", frames, t_work / 300, t_wait / 300, t_swap / 300, worst); t_work = t_wait = t_swap = worst = 0; if (profiling) prof_report(300); }
}
static u32 real_sem;
static void s_sem(CPU* c) { if (testing) M32(c->esp + 16) = 0; to_host(c, real_sem); } /* let several test copies run at once */
static u32 real_mutex;
static void s_mutex(CPU* c) { if (testing) M32(c->esp + 12) = 0; to_host(c, real_mutex); }
/* The game shows some full-screen pictures (scripts give a file name and a time) by spinning on the clock without answering Windows. Same length here, but the processor rests. */
static void picture_shot(void);
static void s_time(CPU* c) {
    static u32 frame = 0xffffffffu, t0, shot;
    if (M32(c->esp) == 0x5026db) {
        if (frame != frames) { frame = frames; t0 = timeGetTime(); shot = 0; note("picture %.260s shown for %u ms at frame %u", (char*)0x757021, M32(0x757128), frames); }
        if (testing && !shot && timeGetTime() - t0 > 300) { shot = 1; picture_shot(); }
        in_picture = 1; Sleep(1);
    } else in_picture = 0;
    c->eax = timeGetTime(); c->esp += 4;
}
static const struct { const char* n; FN f; } shims[] = {
    { "_ftol", s_ftol }, { "_CIpow", s_cipow }, { "_CIacos", s_ciacos }, { "longjmp", s_longjmp }, { "_grBufferSwap@4", s_swap }, { "_grSstWinOpen@28", s_open }, { "CreateSemaphoreA", s_sem }, { "CreateMutexA", s_mutex }, { "timeGetTime", s_time } };
extern char __ImageBase;
#define NSHIM (int)(sizeof shims / sizeof *shims)
#define SHIM_BASE 0xF0000000u

void icall(CPU* c, u32 t) {
    if (t >= T0 && t < T1) {
        int i = slot[t - T0];
        if (!i) { note("call to unknown guest address %08x", t); trap(c, t); return; }
        entries[i - 1].f(c);
    } else if (t - SHIM_BASE < (u32)NSHIM) shims[t - SHIM_BASE].f(c);
    else if (t < 0x10000) { note("call through a null pointer: %08x", t); trap(c, t); }
    else to_host(c, t);
}

/* ---- Windows to guest ---- */
static CPU* __cdecl make_cpu(u32 sp) {
    CPU* c = calloc(1, sizeof(CPU)); u32 a;
    c->fs = (u32)NtCurrentTeb(); c->cw = 0x27f;
    for (a = sp & ~0xfffu; a > sp - 0x40000; a -= 0x1000) (void)M8(a); /* commit pages in order */
    c->hsp = (sp - 0x40000) & ~15u;
    TlsSetValue(tls, c);
    note("thread %lu entered recompiled code", GetCurrentThreadId());
    return c;
}
static u32 __cdecl enter_c(CPU* c, u32* f) {
    CPU save = *c;
    u32 idx = f[7], ret = f[8], e, *b;
    c->eax = f[0]; c->ecx = f[1]; c->edx = f[2]; c->edi = f[3]; c->esi = f[4]; c->ebx = f[5]; c->ebp = f[6];
    c->esp = (u32)&f[8]; c->top = 0; c->depth = 0;
    entries[idx].f(c);
    e = c->esp;
    b = (u32*)(e - 44);
    b[0] = c->depth > 0;
    memcpy(b + 1, &ST(0), 8);
    b[3] = c->eax; b[4] = c->ecx; b[5] = c->edx; b[6] = c->edi; b[7] = c->esi; b[8] = c->ebx; b[9] = c->ebp; b[10] = ret;
    save.cw = c->cw;
    *c = save;
    return (u32)b;
}
static __declspec(naked) void enter_common(void) {
    __asm {
        push ebp
        push ebx
        push esi
        push edi
        push edx
        push ecx
        push eax
        mov esi, esp
        cld
        mov eax, tlsoff
        mov eax, fs:[eax]
        test eax, eax
        jnz ready
        push esi
        call make_cpu
        add esp, 4
    ready:
        mov esp, [eax + 32]
        and esp, 0xfffffff0
        push esi
        push eax
        call enter_c
        mov esp, eax
        pop eax
        test eax, eax
        jz nofp
        fld qword ptr [esp]
    nofp:
        add esp, 8
        pop eax
        pop ecx
        pop edx
        pop edi
        pop esi
        pop ebx
        pop ebp
        ret
    }
}
static LONG WINAPI on_break(EXCEPTION_POINTERS* e) { /* entries too short to hold a jump are left as int3 */
    u32 a = (u32)e->ExceptionRecord->ExceptionAddress;
    if (e->ExceptionRecord->ExceptionCode == EXCEPTION_BREAKPOINT && a >= T0 && a < T1) {
        int i = slot[a - T0];
        if (i) { e->ContextRecord->Eip = (DWORD)(stubs + (i - 1) * 10); return EXCEPTION_CONTINUE_EXECUTION; }
        note("Windows jumped to guest address %08x, which is not a known entry", a);
        guest_trace(e->ContextRecord->Esp);
    }
    return EXCEPTION_CONTINUE_SEARCH;
}
static LONG WINAPI on_crash(EXCEPTION_POINTERS* e) {
    CPU* c = TlsGetValue(tls); char b[200];
    note("CRASH code %08lx at %08lx access %08lx", e->ExceptionRecord->ExceptionCode, e->ContextRecord->Eip,
         e->ExceptionRecord->NumberParameters > 1 ? (DWORD)e->ExceptionRecord->ExceptionInformation[1] : 0);
    where("  crash address", e->ContextRecord->Eip);
    { u32 a, k = 0; for (a = e->ContextRecord->Esp & ~3u; k < 14 && !IsBadReadPtr((void*)a, 4); a += 4) { u32 v = M32(a); HMODULE m = 0;
        if (v > 0x400000 && GetModuleHandleExA(6, (LPCSTR)v, &m) && m && (m != (HMODULE)0x400000 || (v >= HOSTCODE))) { where("  host stack", v); k++; } if (a > e->ContextRecord->Esp + 0x800) break; } }
    if (c) { note("last saved guest state eax %08x ecx %08x edx %08x esp %08x ebp %08x", c->eax, c->ecx, c->edx, c->esp, c->ebp); guest_trace(c->esp); }
    sprintf(b, "The recompiled game crashed at %08lx. Details are in recomp.log.", e->ContextRecord->Eip);
    die(b);
    return EXCEPTION_EXECUTE_HANDLER;
}

/* ---- scripted test mode: HYPE_KEYS=frame:scancode:frames,... HYPE_SHOTS=folder,every ---- */
static struct { u32 at, sc, n; } keys[256]; static int shot_every; static char shot_dir[300];
static void test_setup(void) {
    static char b[8000]; char* q = b;
    if (GetEnvironmentVariableA("HYPE_KEYS", b, sizeof b)) while (n_keys < 256 && sscanf(q, "%u:%x:%u", &keys[n_keys].at, &keys[n_keys].sc, &keys[n_keys].n) == 3) { n_keys++; q = strchr(q, ','); if (!q) break; q++; }
    if (GetEnvironmentVariableA("HYPE_SHOTS", shot_dir, sizeof shot_dir)) { q = strrchr(shot_dir, ','); if (q) { *q = 0; shot_every = atoi(q + 1); } }
    if (GetEnvironmentVariableA("HYPE_CALL", b, sizeof b)) { char* r = b; while (n_calls < 4 && sscanf(r, "%u:%x:%x", &calls[n_calls].at, &calls[n_calls].fn, &calls[n_calls].arg) == 3) { n_calls++; r = strchr(r, ',') ; if (!r) break; r++; } }
    profiling = GetEnvironmentVariableA("HYPE_PROFILE", 0, 0) != 0;
    GetEnvironmentVariableA("HYPE_START", start_level, sizeof start_level);
    GetEnvironmentVariableA("HYPE_LEVEL", first_level, sizeof first_level);
    unpaced = GetEnvironmentVariableA("HYPE_UNPACED", 0, 0) != 0;
    { HMODULE m = GetModuleHandleA("dinput.dll"); if (m) { IMAGE_NT_HEADERS32* h = (void*)((u8*)m + ((IMAGE_DOS_HEADER*)m)->e_lfanew); di_lo = (u32)m; di_hi = di_lo + h->OptionalHeader.SizeOfImage; } }
}
static u32 test_now(void) { /* frame number for scripted keys; it goes on at 60 per second while a movie holds the frames */
    static u32 at = 0xffffffffu, t0; if (!in_picture) { at = 0xffffffffu; return frames; }
    if (at != frames) { at = frames; t0 = timeGetTime(); } return frames + (timeGetTime() - t0) * 60 / 1000;
}
static int test_input(CPU* c, u32 t) { /* replaces the game's DirectInput reads in test mode; true when the call was answered here */
    u32 dev = M32(c->esp + 4), a1 = M32(c->esp + 8), a2 = M32(c->esp + 12), vt; int i;
    if (IsBadReadPtr((void*)dev, 4)) return 0;
    vt = M32(dev); if (vt < di_lo || vt >= di_hi) return 0;
    if (t == M32(vt + 0x1c)) { c->esp += 8; c->eax = 0; return 1; }           /* Acquire */
    if (t == M32(vt + 0x24)) {                                                  /* GetDeviceState */
        memset((void*)a2, 0, a1);
        if (a1 == 256) for (i = 0; i < n_keys; i++) if (test_now() >= keys[i].at && test_now() < keys[i].at + keys[i].n) M8(a2 + (keys[i].sc & 255)) = 0x80;
        c->esp += 16; c->eax = 0; return 1;
    }
    if (t == M32(vt + 0x28)) { u32 n = M32(c->esp + 16); M32(n) = 0; c->esp += 24; c->eax = 0; return 1; } /* GetDeviceData: nothing buffered */
    return 0;
}
static void test_frame(void) {
    static BOOL (WINAPI* rd)(int, u32, u32, u32, u32, u32, void*); static u8 px[640 * 480 * 2]; char p[400]; FILE* f;
    if (!shot_every || frames % shot_every) return;
    if (modern && GetEnvironmentVariableA("HYPE_PNG", 0, 0)) { sprintf(p, "%s\\f%06u.png", shot_dir, frames); modern_shot(p); return; }
    if (!rd) rd = glide_fn("_grLfbReadRegion@28");
    if (!rd || !rd(1, 0, 0, 640, 480, 1280, px)) return;
    sprintf(p, "%s\\f%06u.565", shot_dir, frames); f = fopen(p, "wb"); if (f) { fwrite(px, 1, sizeof px, f); fclose(f); }
}

static void picture_shot(void) { /* test mode: what is on screen while the game holds a picture */
    static u8 px[640 * 480 * 2]; char p[400]; FILE* f; int b; BOOL (WINAPI* rd)(int, u32, u32, u32, u32, u32, void*) = glide_fn("_grLfbReadRegion@28");
    for (b = 0; rd && shot_every && b < 2; b++) if (rd(b, 0, 0, 640, 480, 1280, px)) { sprintf(p, "%s\\picture%06u_%d.raw", shot_dir, frames, b); f = fopen(p, "wb"); if (f) { fwrite(px, 1, sizeof px, f); fclose(f); } }
}
static DWORD WINAPI hang_watch(void* arg) { /* notices when no frame has been drawn for a while and records where the game is stuck */
    u32 seen = 0; int still = 0, n, told = 0;
    for (;;) {
        Sleep(1000);
        if (frames != seen || in_picture) { seen = frames; still = 0; told = 0; continue; }
        if (++still < 8 || !game_thread || told) continue;
        told = 1; note("HANG at frame %u", frames);
        for (n = 0; n < 12; n++) {
            CONTEXT x; u32 st[600]; SIZE_T got = 0; int i, k = 0; CPU* c = main_cpu; x.ContextFlags = CONTEXT_FULL;
            SuspendThread(game_thread); GetThreadContext(game_thread, &x); ReadProcessMemory(GetCurrentProcess(), (void*)x.Esp, st, sizeof st, &got); ResumeThread(game_thread);
            note(" sample eip %08lx eax %08lx ecx %08lx edx %08lx ebx %08lx esi %08lx edi %08lx ebp %08lx esp %08lx", x.Eip, x.Eax, x.Ecx, x.Edx, x.Ebx, x.Esi, x.Edi, x.Ebp, x.Esp);
            if (n % 6 == 0) { char b[700], *q = b; for (i = 0; i < (int)(got / 4) && k < 40; i++) if (st[i] >= HOSTCODE && st[i] < HOSTCODE + 0xC00000) { q += sprintf(q, " %08x", st[i]); k++; } note(" returns%s", b); guest_trace(c->esp); }
            Sleep(40);
        }
        if (testing) recent_calls(40);
    }
}
static DWORD WINAPI audio_watch(void* arg) { /* test mode only: measure this program's own sound output, or mute it */
    IMMDeviceEnumerator* en = 0; IMMDevice* dv = 0; IAudioSessionManager2* sm = 0; int loop, mute = arg != 0, n, i, sec = 0; float top = 0, v; double sum = 0; int cnt = 0, loud = 0;
    CoInitializeEx(0, COINIT_MULTITHREADED);
    if (FAILED(CoCreateInstance(&CLSID_MMDeviceEnumerator, 0, CLSCTX_ALL, &IID_IMMDeviceEnumerator, (void**)&en)) || FAILED(IMMDeviceEnumerator_GetDefaultAudioEndpoint(en, eRender, eConsole, &dv)) ||
        FAILED(IMMDevice_Activate(dv, &IID_IAudioSessionManager2, CLSCTX_ALL, 0, (void**)&sm))) { note("sound: no output device"); return 0; }
    for (loop = 1;; loop++) {
        IAudioSessionEnumerator* se = 0; Sleep(50);
        if (FAILED(IAudioSessionManager2_GetSessionEnumerator(sm, &se))) continue;
        IAudioSessionEnumerator_GetCount(se, &n);
        for (i = 0; i < n; i++) {
            IAudioSessionControl* sc = 0; IAudioSessionControl2* c2 = 0; DWORD pid = 0;
            if (FAILED(IAudioSessionEnumerator_GetSession(se, i, &sc))) continue;
            if (SUCCEEDED(IAudioSessionControl_QueryInterface(sc, &IID_IAudioSessionControl2, (void**)&c2))) {
                IAudioSessionControl2_GetProcessId(c2, &pid);
                if (pid == GetCurrentProcessId()) {
                    METER* mi = 0; ISimpleAudioVolume* sv = 0;
                    if (mute) { if (SUCCEEDED(IAudioSessionControl_QueryInterface(sc, &IID_ISimpleAudioVolume, (void**)&sv))) { ISimpleAudioVolume_SetMute(sv, TRUE, 0); ISimpleAudioVolume_Release(sv); } }
                    else if (SUCCEEDED(IAudioSessionControl_QueryInterface(sc, &IID_IAudioMeterInformation, (void**)&mi))) { if (SUCCEEDED(mi->lpVtbl->GetPeakValue(mi, &v))) { if (v > top) top = v; sum += v; cnt++; loud += v > 0.005f; } mi->lpVtbl->Release(mi); }
                }
                IAudioSessionControl2_Release(c2);
            }
            IAudioSessionControl_Release(sc);
        }
        IAudioSessionEnumerator_Release(se);
        if (!mute && loop % 60 == 0) { note("sound at frame %u: loudest %.3f, average %.3f, audible %d%% of the time", frames, top, cnt ? sum / cnt : 0, cnt ? 100 * loud / cnt : 0); top = 0; sum = 0; cnt = loud = 0; }
    }
}

/* ---- startup ---- */
static void load_guest(void) {
    static u8 f[4 << 20]; char p[MAX_PATH], *q; FILE* h; u32 n, i, k, x = 2166136261u; DWORD old;
    IMAGE_NT_HEADERS32 *nt, *me; IMAGE_SECTION_HEADER* s; IMAGE_IMPORT_DESCRIPTOR* d; int missing = 0;
    if (guest != (u8*)T0) die("The program was linked at the wrong address.");
    GetModuleFileNameA(0, p, MAX_PATH); q = strrchr(p, '\\'); strcpy(q + 1, GUEST_FILE);
    h = fopen(p, "rb");
    if (!h) die("Put your own " GUEST_FILE " next to this program.");
    n = (u32)fread(f, 1, sizeof f, h); fclose(h);
    for (i = 0; i < n; i++) x = (x ^ f[i]) * 16777619u;
    if (n != GUEST_SIZE || x != GUEST_HASH) die(GUEST_FILE " is not the version this program was built from.");
    nt = (void*)(f + ((IMAGE_DOS_HEADER*)f)->e_lfanew); s = IMAGE_FIRST_SECTION(nt);
    for (i = 0; i < nt->FileHeader.NumberOfSections; i++) memcpy((u8*)0x400000 + s[i].VirtualAddress, f + s[i].PointerToRawData, s[i].SizeOfRawData);
    for (i = 0; i < (u32)n_spans; i++) memset((void*)spans[i].a, 0xCC, spans[i].n); /* no original instruction stays executable */
    slot = calloc(T1 - T0, sizeof *slot);
    stubs = VirtualAlloc(0, n_entries * 10, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE);
    for (i = 0; i < (u32)n_entries; i++) {
        u8 *t = stubs + i * 10, *a = (u8*)entries[i].a;
        slot[entries[i].a - T0] = i + 1;
        t[0] = 0x68; *(u32*)(t + 1) = i; t[5] = 0xE9; *(u32*)(t + 6) = (u32)enter_common - (u32)(t + 10);
        if (entries[i].room) { a[0] = 0xE9; *(u32*)(a + 1) = (u32)t - (u32)(a + 5); }
    }
    import_dir = (void*)((u8*)0x400000 + nt->OptionalHeader.DataDirectory[1].VirtualAddress);
    start_modern();
    for (d = (void*)((u8*)0x400000 + nt->OptionalHeader.DataDirectory[1].VirtualAddress); d->Name; d++) {
        const char* dn = (char*)0x400000 + d->Name; int gl = modern && !_stricmp(dn, "glide3x.dll"); HMODULE m = gl ? modern : LoadLibraryA(dn);
        u32 *nm = (u32*)(0x400000 + (d->OriginalFirstThunk ? d->OriginalFirstThunk : d->FirstThunk)), *at = (u32*)(0x400000 + d->FirstThunk);
        if (!m) { note("cannot load %s, error %lu", dn, GetLastError()); missing++; continue; }
        for (; *nm; nm++, at++) {
            const char* fn = (*nm & 0x80000000u) ? (char*)(*nm & 0xffff) : (char*)0x400000 + *nm + 2;
            u32 r = gl ? modern_glide(fn) : (u32)GetProcAddress(m, fn);
            if (!r) { note((*nm & 0x80000000u) ? "missing %s #%d" : "missing %s %s", dn, fn); missing++; }
            if (!(*nm & 0x80000000u)) for (k = 0; k < (u32)NSHIM; k++) if (!strcmp(fn, shims[k].n)) { if (shims[k].f == s_swap) real_swap = r; if (shims[k].f == s_open) real_open = r; if (shims[k].f == s_sem) real_sem = r; if (shims[k].f == s_mutex) real_mutex = r; r = SHIM_BASE + k; }
            *at = r;
        }
    }
    if (missing) die("Some Windows components the game needs are missing. Details are in recomp.log.");
    me = (void*)((u8*)0x400000 + ((IMAGE_DOS_HEADER*)0x400000)->e_lfanew); /* expose the game's icons, menus and strings */
    VirtualProtect(me, sizeof *me, PAGE_READWRITE, &old);
    me->OptionalHeader.DataDirectory[2] = nt->OptionalHeader.DataDirectory[2];
    me->OptionalHeader.DataDirectory[0] = nt->OptionalHeader.DataDirectory[0]; /* the sound libraries look functions up by name */
    VirtualProtect(me, sizeof *me, old, &old);
    FlushInstructionCache(GetCurrentProcess(), 0, 0);
}
int WINAPI WinMain(HINSTANCE a, HINSTANCE b, LPSTR l, int s) {
    CPU* c = calloc(1, sizeof(CPU)); u8* g; char p[MAX_PATH];
    GetModuleFileNameA(0, p, MAX_PATH); strcpy(strrchr(p, '\\') + 1, "recomp.log");
    testing = GetEnvironmentVariableA("HYPE_LOG", p, sizeof p) != 0;
    logf_ = fopen(p, "w");
    GetModuleFileNameA(0, p, MAX_PATH); strcpy(strrchr(p, '\\') + 1, "Hype_recomp.ini");
    strcpy(ini_path, p); rate = GetPrivateProfileIntA("Video", "FrameRate", 60, p); if (!rate) rate = 60; if (rate < 20) rate = 20; if (rate > 60) rate = 60;
    timeBeginPeriod(1);
    DisableProcessWindowsGhosting(); /* the held pictures would otherwise count as "Not responding" */
    tls = TlsAlloc();
    if (tls >= 64) die("No fast thread slot available.");
    tlsoff = 0xE10 + tls * 4;
    load_guest();
    exit_fn = (u32)GetProcAddress(GetModuleHandleA("msvcrt.dll"), "exit");
    if (!modern) M32(0x5e8938) = rate == 50 ? 50 : rate + 10; /* the game's own limiter, originally 50; s_swap does the exact timing */
    test_setup();
    CreateThread(0, 0, hang_watch, 0, 0, 0);
    if (testing) { char v[8] = ""; GetEnvironmentVariableA("HYPE_SOUND", v, sizeof v); CreateThread(0, 0, audio_watch, (void*)(v[0] != '1'), 0, 0); }
    AddVectoredExceptionHandler(1, on_break);
    SetUnhandledExceptionFilter(on_crash);
    g = _alloca(0x200000);
    c->fs = (u32)NtCurrentTeb(); c->cw = 0x27f;
    c->esp = ((u32)g + 0x200000 - 256) & ~15u;
    M32(c->esp) = 0xDEAD0001u;
    TlsSetValue(tls, c); main_cpu = c;
    note("starting, %d functions", n_entries);
    icall(c, GUEST_ENTRY);
    note("finished, result %u", c->eax);
    return (int)c->eax;
}





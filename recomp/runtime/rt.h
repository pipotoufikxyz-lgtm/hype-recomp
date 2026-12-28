#pragma once
#include <windows.h>
#include <math.h>
#include <intrin.h>
#ifdef __MINGW32__
#include <cpuid.h>
#undef __cpuidex
#define __cpuidex(r, a, c) __cpuid_count(a, c, (r)[0], (r)[1], (r)[2], (r)[3])
#endif
#include <setjmp.h>
#include <stdint.h>
typedef uint8_t u8; typedef uint16_t u16; typedef uint32_t u32; typedef uint64_t u64;
typedef int8_t i8; typedef int16_t i16; typedef int32_t i32; typedef int64_t i64;
typedef struct CPU {
    u32 eax, ecx, edx, ebx, esp, ebp, esi, edi;
    u32 hsp, tgt, hfl, pad; double hf;
    double st[8];
    u32 top, cc, cw, rsp;
    i32 depth, fuel;
    u32 fs, efl;
} CPU;
#define M8(a) (*(volatile u8*)(a))
#define M16(a) (*(volatile u16*)(a))
#define M32(a) (*(volatile u32*)(a))
#define M64(a) (*(volatile u64*)(a))
#define MF(a) (*(volatile float*)(a))
#define MD(a) (*(volatile double*)(a))
#define ST(i) c->st[(c->top + (i)) & 7]
#define PUSH(v) (c->top = (c->top - 1) & 7, c->depth++, c->st[c->top] = (v))
#define POP() (c->top = (c->top + 1) & 7, c->depth--)
#define FCOM(a, b) do { double p_ = (a), q_ = (b); c->cc = (p_ > q_) ? 0 : (p_ < q_) ? 0x100 : (p_ == q_) ? 0x4000 : 0x4500; } while (0)
#define FSW() (u16)(c->cc | (c->top << 11))
#define PAR(r) (!(__builtin_popcount((u8)(r)) & 1))
#define SAVE() (c->eax = eax, c->ecx = ecx, c->edx = edx, c->ebx = ebx, c->esp = esp, c->ebp = ebp, c->esi = esi, c->edi = edi)
#define FUEL() if (--c->fuel < 0) { stop(c); return; }
void stop(CPU*); void trap(CPU*, u32); void icall(CPU*, u32); void* sj_new(CPU*); void sj_back(CPU*);
double x_sin(double), x_cos(double), x_tan(double), x_atan(double, double), ld80(u32);
void st80(u32, double);
double x_yl2x(double, double), x_2xm1(double), x_scale(double, double);
double rnd(CPU*, double); i32 toi32(CPU*, double); i16 toi16(CPU*, double); i64 toi64(CPU*, double);
void div32(CPU*, u32*, u32*, u32); void idiv32(CPU*, u32*, u32*, u32);
void div16(CPU*, u32*, u32*, u32); void idiv16(CPU*, u32*, u32*, u32);
void div8(CPU*, u32*, u32*, u32); void idiv8(CPU*, u32*, u32*, u32);
typedef void (*FN)(CPU*);
typedef struct { u32 a; FN f; } ENT;
#define LOAD() (eax = c->eax, ecx = c->ecx, edx = c->edx, ebx = c->ebx, esp = c->esp, ebp = c->ebp, esi = c->esi, edi = c->edi)
#include "decl.h"

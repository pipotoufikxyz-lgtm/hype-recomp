"""x86-32 to C lifter. Input comes from discovery.json; no game code is stored in this file."""
import re

R32 = ["eax", "ecx", "edx", "ebx", "esp", "ebp", "esi", "edi"]
R16 = {r[1:]: r for r in R32}
R8 = {"al": ("eax", 0), "cl": ("ecx", 0), "dl": ("edx", 0), "bl": ("ebx", 0),
      "ah": ("eax", 8), "ch": ("ecx", 8), "dh": ("edx", 8), "bh": ("ebx", 8)}
SZ = {"byte": 8, "word": 16, "dword": 32, "qword": 64, "xword": 80, "tbyte": 80}


class Unsupported(Exception):
    pass


def operand(o):
    if o in R32: return ("r", 32, o)
    if o in R16: return ("r", 16, o)
    if o in R8: return ("r", 8, o)
    m = re.fullmatch(r"(?:(\w+) ptr )?(?:(\w\w):)?\[(.+)\]", o)
    if m:
        if m.group(2) in ("fs", "gs"): raise Unsupported("segment")
        addr = re.sub(r"0x[0-9a-f]+|\b\d+\b", lambda q: q.group(0) + "u", m.group(3))
        return ("m", SZ.get(m.group(1), 32), "(u32)(%s)" % addr)
    if re.fullmatch(r"-?(0x[0-9a-f]+|\d+)", o): return ("i", 0, int(o, 0))
    raise Unsupported("operand " + o)


def rd(p, n):
    k, s, v = p
    if k == "i": return "0x%xu" % (v & ((1 << n) - 1))
    if k == "m": return "M%d(%s)" % (n, v)
    if s == 32: return v
    if s == 16: return "((u16)%s)" % R16[v]
    r, h = R8[v]
    return "((u8)(%s>>%d))" % (r, h) if h else "((u8)%s)" % r


def wr(p, n, x):
    k, s, v = p
    if k == "m": return "M%d(%s)=(u%d)(%s);" % (n, v, n, x)
    if s == 32: return "%s=(u32)(%s);" % (v, x)
    if s == 16:
        r = R16[v]
        return "%s=(%s&0xffff0000u)|(u16)(%s);" % (r, r, x)
    r, h = R8[v]
    return "%s=(%s&0x%xu)|((u32)(u8)(%s)<<%d);" % (r, r, 0xffffffff ^ (0xff << h), x, h)


CC = {"e": "zf", "ne": "!zf", "b": "cf", "ae": "!cf", "be": "(cf|zf)", "a": "!(cf|zf)",
      "s": "sf", "ns": "!sf", "l": "(sf!=of)", "ge": "(sf==of)", "le": "(zf|(sf!=of))",
      "g": "!(zf|(sf!=of))", "o": "of", "no": "!of", "p": "PAR(pr)", "np": "!PAR(pr)"}


def szf(n):
    return "zf=!r;sf=r>>%d;pr=(u8)r;" % (n - 1)


MEMFP = {
    (0xd9, 0): "{double v=(double)MF(@);PUSH(v);}", (0xd9, 2): "MF(@)=(float)ST(0);",
    (0xd9, 3): "MF(@)=(float)ST(0);POP();", (0xd9, 5): "c->cw=M16(@);", (0xd9, 7): "M16(@)=(u16)c->cw;",
    (0xdb, 0): "{double v=(double)(i32)M32(@);PUSH(v);}", (0xdb, 2): "M32(@)=(u32)toi32(c,ST(0));",
    (0xdb, 3): "M32(@)=(u32)toi32(c,ST(0));POP();", (0xdb, 5): "{double v=ld80(@);PUSH(v);}",
    (0xdb, 7): "st80(@,ST(0));POP();",
    (0xdd, 0): "{double v=MD(@);PUSH(v);}", (0xdd, 2): "MD(@)=ST(0);", (0xdd, 3): "MD(@)=ST(0);POP();",
    (0xdd, 7): "M16(@)=FSW();",
    (0xdf, 0): "{double v=(double)(i16)M16(@);PUSH(v);}", (0xdf, 2): "M16(@)=(u16)toi16(c,ST(0));",
    (0xdf, 3): "M16(@)=(u16)toi16(c,ST(0));POP();", (0xdf, 5): "{double v=(double)(i64)M64(@);PUSH(v);}",
    (0xdf, 7): "M64(@)=(u64)toi64(c,ST(0));POP();"}
CONSTFP = {
    0xe0: "ST(0)=-ST(0);", 0xe1: "ST(0)=fabs(ST(0));", 0xe4: "FCOM(ST(0),0.0);", 0xe8: "PUSH(1.0);",
    0xea: "PUSH(1.44269504088896340736);", 0xec: "PUSH(0.30102999566398119521);", 0xed: "PUSH(0.69314718055994530942);",
    0xf1: "ST(1)=x_yl2x(ST(1),ST(0));POP();", 0xf0: "ST(0)=x_2xm1(ST(0));", 0xfd: "ST(0)=x_scale(ST(0),ST(1));",
    0xeb: "PUSH(3.14159265358979323846);", 0xee: "PUSH(0.0);", 0xf2: "ST(0)=x_tan(ST(0));PUSH(1.0);",
    0xf3: "ST(1)=x_atan(ST(1),ST(0));POP();", 0xfa: "ST(0)=sqrt(ST(0));",
    0xfe: "ST(0)=x_sin(ST(0));c->cc&=~0x400u;", 0xff: "ST(0)=x_cos(ST(0));c->cc&=~0x400u;",
    0xfc: "ST(0)=rnd(c,ST(0));"}


def x87(raw, ops):
    """Decoded from raw bytes, so disassembler naming differences do not matter."""
    b = raw.lstrip(b"\x66\x67\x26\x2e\x36\x3e\x64\x65")
    op, mr = b[0], b[1]
    g, i = (mr >> 3) & 7, mr & 7
    A = ["{0}+{1}", "{0}*{1}", None, None, "{0}-{1}", "{1}-{0}", "{0}/{1}", "{1}/{0}"]
    if mr < 0xc0:
        a = operand(ops)[2]
        src = {0xd8: "(double)MF(%s)", 0xdc: "MD(%s)", 0xda: "(double)(i32)M32(%s)",
               0xde: "(double)(i16)M16(%s)"}.get(op)
        if src:
            src = src % a
            if g in (2, 3): return "FCOM(ST(0),%s);" % src + ("POP();" if g == 3 else "")
            return "ST(0)=" + A[g].format("ST(0)", src) + ";"
        t = MEMFP.get((op, g))
        if not t: raise Unsupported("x87 %02x/%d" % (op, g))
        return t.replace("@", a)
    s = "ST(%d)" % i
    if op == 0xd8:
        if g in (2, 3): return "FCOM(ST(0),%s);" % s + ("POP();" if g == 3 else "")
        return "ST(0)=" + A[g].format("ST(0)", s) + ";"
    if op in (0xdc, 0xde) and g not in (2, 3):
        e = ["{0}+{1}", "{0}*{1}", 0, 0, "{1}-{0}", "{0}-{1}", "{1}/{0}", "{0}/{1}"][g].format(s, "ST(0)")
        return s + "=" + e + ";" + ("POP();" if op == 0xde else "")
    if (op, mr) in ((0xde, 0xd9), (0xda, 0xe9)): return "FCOM(ST(0),ST(1));POP();POP();"
    if op == 0xdd:
        t = {0: "", 2: s + "=ST(0);", 3: s + "=ST(0);POP();", 4: "FCOM(ST(0),%s);" % s,
             5: "FCOM(ST(0),%s);POP();" % s}.get(g)
        if t is not None: return t
    if op == 0xdf and mr == 0xe0: return "eax=(eax&0xffff0000u)|FSW();"
    if op == 0xdb and mr == 0xe2: return ""
    if op == 0xdb and mr == 0xe3: return "c->top=0;c->cc=0;c->depth=0;c->cw=0x37f;"
    if op == 0xd9:
        if g == 0: return "{double v=%s;PUSH(v);}" % s
        if g == 1: return "{double v=ST(0);ST(0)=%s;%s=v;}" % (s, s)
        if mr in CONSTFP: return CONSTFP[mr]
    raise Unsupported("x87 %02x %02x" % (op, mr))


def string_op(rep, k, z):
    b = {"b": 8, "w": 16, "d": 32}[z]
    s = b // 8
    acc = {8: "(u8)eax", 16: "(u16)eax", 32: "eax"}[b]
    if k == "movs": body = "M%d(edi)=M%d(esi);esi+=%d;edi+=%d;" % (b, b, s, s)
    elif k == "stos": body = "M%d(edi)=%s;edi+=%d;" % (b, acc, s)
    elif k == "lods":
        body = {8: "eax=(eax&0xffffff00u)|M8(esi);", 16: "eax=(eax&0xffff0000u)|M16(esi);",
                32: "eax=M32(esi);"}[b] + "esi+=%d;" % s
    elif k == "scas":
        body = "{u%d x=%s,y=M%d(edi),r=x-y;cf=x<y;of=((x^y)&(x^r))>>%d;%sedi+=%d;}" % (b, acc, b, b - 1, szf(b), s)
    else:
        body = "{u%d x=M%d(esi),y=M%d(edi),r=x-y;cf=x<y;of=((x^y)&(x^r))>>%d;%sesi+=%d;edi+=%d;}" % (
            b, b, b, b - 1, szf(b), s, s)
    if not rep: return body
    if k in ("scas", "cmps"):
        return "while(ecx){ecx--;%sif(%s)break;}" % (body, "zf" if rep == "repne" else "!zf")
    return "while(ecx){%secx--;}" % body


def shift(m, P):
    d = P[0]
    n = d[1]
    ct = rd(P[1], 8) if len(P) > 1 else "1u"
    if m == "sar":
        e = "(u%d)((i%d)x>>(k>%d?%d:k))" % (n, n, n - 1, n - 1)
        f = "cf=((i32)(i%d)x>>(k-1))&1;of=0;" % n
    elif m == "shr":
        e = "(u%d)((u64)x>>k)" % n
        f = "cf=((u64)x>>(k-1))&1;of=x>>%d;" % (n - 1)
    else:
        e = "(u%d)((u64)x<<k)" % n
        f = "cf=((u64)x<<k>>%d)&1;of=cf^(r>>%d);" % (n, n - 1)
    return "{u%d x=%s;u32 k=%s&31;if(k){u%d r=%s;%s%s%s}}" % (n, rd(d, n), ct, n, e, f, szf(n), wr(d, n, "r"))


def widemul(m, d):
    n = d[1]
    s = "i" if m == "imul" else "u"
    ax, dx = ("r", 16, "ax"), ("r", 16, "dx")
    if n == 32:
        return "{%s64 t=(%s64)(%s32)eax*(%s64)(%s32)%s;eax=(u32)t;edx=(u32)((u64)t>>32);cf=of=%s;}" % (
            s, s, s, s, s, rd(d, 32), "t!=(i32)t" if s == "i" else "edx!=0")
    if n == 16:
        return "{%s32 t=(%s32)(%s16)eax*(%s32)(%s16)%s;%s%scf=of=%s;}" % (
            s, s, s, s, s, rd(d, 16), wr(ax, 16, "t"), wr(dx, 16, "(u32)t>>16"),
            "t!=(i16)t" if s == "i" else "((u32)t>>16)!=0")
    return "{%s32 t=(%s32)(%s8)eax*(%s32)(%s8)%s;%scf=of=%s;}" % (
        s, s, s, s, s, rd(d, 8), wr(ax, 16, "t"), "t!=(i8)t" if s == "i" else "((u32)t>>8&255)!=0")


def lift(a, n, m, o, raw):
    """C text for one instruction that does not branch."""
    if m in ("nop", "wait", "cld"): return ""
    if m[0] == "f": return x87(raw, o)
    q = re.fullmatch(r"(?:(rep|repe|repne) )?(movs|stos|scas|lods|cmps)([bwd])", m)
    if q: return string_op(*q.groups())
    P = [operand(x) for x in o.split(", ")] if o else []
    d = P[0] if P else None
    N = next((p[1] for p in P if p[0] == "r"), next((p[1] for p in P if p[0] == "m"), 32))
    if m == "mov": return wr(d, N, rd(P[1], N))
    if m in ("movsx", "movzx"):
        s = P[1][1]
        return wr(d, d[1], ("(i32)(i%d)" % s if m == "movsx" else "") + rd(P[1], s))
    if m == "lea": return wr(d, d[1], P[1][2])
    if m == "push":
        if d[0] != "i" and d[1] != 32: raise Unsupported("push size")
        return "{u32 v=%s;esp-=4;M32(esp)=v;}" % rd(d, 32)
    if m == "pop":
        if d[1] != 32: raise Unsupported("pop size")
        return "{u32 v=M32(esp);esp+=4;%s}" % wr(d, 32, "v")
    if m == "leave": return "esp=ebp;ebp=M32(esp);esp+=4;"
    if m == "xchg": return "{u%d x=%s,y=%s;%s%s}" % (N, rd(d, N), rd(P[1], N), wr(d, N, "y"), wr(P[1], N, "x"))
    H = "{u%d x=%s" % (N, rd(d, N)) if d else ""
    if m in ("add", "sub", "cmp", "adc", "sbb"):
        y = rd(P[1], N)
        cy = "+cf" if m in ("adc", "sbb") else ""
        if m in ("sub", "cmp", "sbb"):
            f = "cf=(u64)x<(u64)y%s;of=((x^y)&(x^r))>>%d;" % (cy, N - 1)
            e = "-(y%s)" % cy
        else:
            f = "cf=((u64)x+y%s)>>%d;of=((x^r)&(y^r))>>%d;" % (cy, N, N - 1)
            e = "+y" + cy
        return H + ",y=%s,r=x%s;%s%s%s}" % (y, e, f, szf(N), "" if m == "cmp" else wr(d, N, "r"))
    if m in ("and", "or", "xor", "test"):
        c = {"and": "&", "test": "&", "or": "|", "xor": "^"}[m]
        return H + ",r=x%s%s;cf=of=0;%s%s}" % (c, rd(P[1], N), szf(N), "" if m == "test" else wr(d, N, "r"))
    if m == "inc": return H + ",r=x+1;of=r==0x%xu;%s%s}" % (1 << (N - 1), szf(N), wr(d, N, "r"))
    if m == "dec": return H + ",r=x-1;of=r==0x%xu;%s%s}" % ((1 << (N - 1)) - 1, szf(N), wr(d, N, "r"))
    if m == "neg": return H + ",r=0-x;cf=x!=0;of=x==0x%xu;%s%s}" % (1 << (N - 1), szf(N), wr(d, N, "r"))
    if m == "not": return wr(d, N, "~" + rd(d, N))
    if m in ("shl", "sal", "shr", "sar"): return shift(m, P)
    if m in ("rol", "ror") and d[1] == 32:
        ct = rd(P[1], 8) if len(P) > 1 else "1u"
        e, f = ("(x<<k)|(x>>(32-k))", "cf=r&1;") if m == "rol" else ("(x>>k)|(x<<(32-k))", "cf=r>>31;")
        return "{u32 x=%s,k=%s&31;if(k){u32 r=%s;%s%s}}" % (rd(d, 32), ct, e, f, wr(d, 32, "r"))
    if m in ("shld", "shrd") and N == 32:
        e, f = ("(x<<k)|(y>>(32-k))", "(x>>(32-k))&1") if m == "shld" else ("(x>>k)|(y<<(32-k))", "(x>>(k-1))&1")
        return "{u32 x=%s,y=%s,k=%s&31;if(k){u32 r=%s;cf=%s;%s%s}}" % (
            rd(d, 32), rd(P[1], 32), rd(P[2], 8), e, f, szf(32), wr(d, 32, "r"))
    if m == "imul" and len(P) > 1:
        x, y = (P[0], P[1]) if len(P) == 2 else (P[1], P[2])
        N = d[1]
        return "{i64 t=(i64)(i%d)%s*(i64)(i%d)%s;%scf=of=t!=(i%d)t;}" % (N, rd(x, N), N, rd(y, N), wr(d, N, "t"), N)
    if m in ("mul", "imul"): return widemul(m, d)
    if m in ("div", "idiv"): return "%s%d(c,&eax,&edx,%s);" % (m, d[1], rd(d, d[1]))
    if m == "cdq": return "edx=(u32)((i32)eax>>31);"
    if m == "cwde": return "eax=(u32)(i32)(i16)eax;"
    if m == "cbw": return wr(("r", 16, "ax"), 16, "(i16)(i8)eax")
    if m == "cwd": return wr(("r", 16, "dx"), 16, "(i16)eax>>15")
    if m.startswith("set"): return wr(d, 8, CC[m[3:]])
    if m == "clc": return "cf=0;"
    if m == "stc": return "cf=1;"
    if m == "sahf": return "{u32 h=eax>>8;cf=h&1;zf=(h>>6)&1;sf=(h>>7)&1;pr=(h&4)?0:1;}"
    raise Unsupported(m)


def body(seed, ins, tables, limit):
    B, W = set(), [seed]
    while W:
        a = W.pop()
        while a not in B:
            if a not in ins: raise Unsupported("leaves discovered code")
            B.add(a)
            if len(B) > limit: raise Unsupported("size")
            n, m, o = ins[a]
            if m == "call": raise Unsupported("call")
            if m in ("ret", "int3", "hlt"): break
            if m == "jmp":
                if o.startswith("0x"):
                    a = int(o, 16)
                    continue
                if a in tables:
                    W += tables[a][1]
                    break
                raise Unsupported("indirect jump")
            if m[0] == "j" and o.startswith("0x"): W.append(int(o, 16))
            elif m.startswith("loop"): raise Unsupported("loop")
            a += n
    return sorted(B)


def function(seed, ins, tables, raw, limit=600):
    B = body(seed, ins, tables, limit)
    S, T = set(B), {seed}
    for j, a in enumerate(B):
        n, m, o = ins[a]
        if m[0] == "j":
            if o.startswith("0x"): T.add(int(o, 16))
            elif a in tables: T |= set(tables[a][1])
        if m not in ("ret", "int3", "hlt", "jmp") and (j + 1 >= len(B) or B[j + 1] != a + n):
            if a + n not in S: raise Unsupported("falls through")
            T.add(a + n)
    go = lambda a, t: ("FUEL();" if t <= a else "") + "goto L_%x;" % t
    X = ["void f_%x(CPU*c){u32 eax=c->eax,ecx=c->ecx,edx=c->edx,ebx=c->ebx,esp=c->esp,ebp=c->ebp,"
         "esi=c->esi,edi=c->edi;u32 cf=0,zf=0,sf=0,of=0,pr=0;goto L_%x;" % (seed, seed)]
    for j, a in enumerate(B):
        n, m, o = ins[a]
        nx = a + n
        if a in T: X.append("L_%x:;" % a)
        if m == "ret":
            X.append("c->rsp=esp;esp+=%du;SAVE();return;" % (4 + (int(o, 0) if o else 0)))
        elif m in ("int3", "hlt"):
            X.append("trap(c);return;")
        elif m == "jmp" and o.startswith("0x"):
            X.append(go(a, int(o, 16)))
        elif m == "jmp":
            q = re.search(r"\[(\w+)\*4", o).group(1)
            t, L = tables[a]
            X.append("switch(M32(0x%xu+%s*4u)){%s default:trap(c);return;}" % (
                t, q, "".join("case 0x%xu:%s" % (v, go(a, v)) for v in sorted(set(L)))))
        else:
            if m[0] == "j":
                X.append("if(%s){%s}" % ("!ecx" if m == "jecxz" else CC[m[1:]], go(a, int(o, 16))))
            else:
                X.append(lift(a, n, m, o, raw(a, n)))
            if j + 1 >= len(B) or B[j + 1] != nx: X.append("goto L_%x;" % nx)
    return "\n".join(X) + "}"

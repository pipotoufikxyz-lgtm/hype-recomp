"""Translate every function of the program to C and compile it. Run after discover.py; link.py makes the program."""
import json,re,collections,subprocess,os,glob,time
import concurrent.futures as cf
import pefile,lifter,paths
d=paths.BUILD
from lifter import Unsupported,CC,rd
D=json.load(open(d+r"\discovery.json")); ins={int(a):tuple(v) for a,v in D["ins"].items()}
tables={int(a):v for a,v in D["tables"].items()}; thunks={int(a):v for a,v in D["thunks"].items()}; funcs=set(D["funcs"])
img=bytes(pefile.PE(paths.original()).get_memory_mapped_image()); raw=lambda a,n: img[a-0x400000:a-0x400000+n]
base=lifter.operand
def operand(o):
    m=re.fullmatch(r"(?:(\w+) ptr )?fs:\[(.+)\]",o)
    if m: return ("m",lifter.SZ.get(m.group(1),32),"c->fs+(u32)(%s)"%re.sub(r"0x[0-9a-f]+|\b\d+\b",lambda q:q.group(0)+"u",m.group(2)))
    return base(o)
lifter.operand=operand
SPECIAL={"rdtsc":"{u64 t=__rdtsc();eax=(u32)t;edx=(u32)(t>>32);}","cpuid":"{int r[4];__cpuidex(r,(int)eax,(int)ecx);eax=r[0];ebx=r[1];ecx=r[2];edx=r[3];}",
 "pushfd":"esp-=4;M32(esp)=0x202u|c->efl|(cf&1)|((zf&1)<<6)|((sf&1)<<7)|((of&1)<<11);","popfd":"{u32 v=M32(esp);esp+=4;c->efl=v&0x240000u;cf=v&1;zf=(v>>6)&1;sf=(v>>7)&1;of=(v>>11)&1;}"}
unres=collections.Counter()
def body(seed):
    B=set(); W=[seed]
    while W:
        a=W.pop()
        while a not in B and (a==seed or a not in funcs):
            if a not in ins: raise Unsupported("leaves discovered code")
            B.add(a); n,m,o=ins[a]
            if m in("ret","int3","hlt"): break
            if m=="jmp":
                if o.startswith("0x"): a=int(o,16); continue
                if a in tables: W+=tables[a][1]
                break
            if (m[0]=="j" or m.startswith("loop")) and o.startswith("0x"): W.append(int(o,16))
            a+=n
    return sorted(B)
def function(seed):
    B=body(seed); S=set(B); T={seed}
    def go(t):
        if t in S: T.add(t); return "goto L_%x;"%t
        if t in funcs: return "SAVE();f_%x(c);return;"%t
        raise Unsupported("jump outside code")
    out=[]
    for j,a in enumerate(B):
        n,m,o=ins[a]; nx=a+n; x=""; ends=False
        if m=="ret": x="esp+=%du;SAVE();return;"%(4+(int(o,0) if o else 0)); ends=True
        elif m in("int3","hlt"): x="SAVE();trap(c,0x%xu);return;"%a; ends=True
        elif m=="jmp":
            ends=True
            if o.startswith("0x"): x=go(int(o,16))
            elif a in tables:
                q=re.search(r"\[(\w+)\*4",o).group(1); t,L=tables[a]
                x="switch(M32(0x%xu+%s*4u)){%s default:SAVE();trap(c,0x%xu);return;}"%(t,q,"".join("case 0x%xu:%s"%(v,go(v)) for v in sorted(set(L))),a)
            else: x="{u32 t=%s;SAVE();icall(c,t);return;}"%rd(operand(o),32)
        elif m=="call":
            push="esp-=4;M32(esp)=0x%xu;SAVE();"%nx
            if o.startswith("0x"):
                t=int(o,16)
                if t in thunks:
                    s=thunks[t][1]
                    x=push+("{void**j=sj_new(c);if(__builtin_setjmp(j))sj_back(c);}LOAD();" if s=="_setjmp3" else "f_%x(c);LOAD();"%t)
                elif t in funcs: x=push+"f_%x(c);LOAD();"%t
                else: unres[t]+=1; x=push+"icall(c,0x%xu);LOAD();"%t
            else: x="{u32 t=%s;%sicall(c,t);LOAD();}"%(rd(operand(o),32),push)
        elif m.startswith("loop"): x="ecx--;if(ecx%s){%s}"%({"loop":"","loopne":"&&!zf","loope":"&&zf"}[m],go(int(o,16)))
        elif m[0]=="j": x="if(%s){%s}"%("!ecx" if m=="jecxz" else CC[m[1:]],go(int(o,16)))
        elif m in SPECIAL: x=SPECIAL[m]
        elif m=="rcr" and o.endswith(", 1"): r=o[:3]; x="{u32 t=%s&1;%s=(%s>>1)|(cf<<31);cf=t;}"%(r,r,r)
        else: x=lifter.lift(a,n,m,o,raw(a,n))
        if not ends and (j+1>=len(B) or B[j+1]!=nx): x+=go(nx)
        out.append((a,x))
    return ("void %s_%x(CPU*c){u32 eax,ecx,edx,ebx,esp,ebp,esi,edi,cf=0,zf=0,sf=0,of=0,pr=0;LOAD();goto L_%x;\n"%("o" if seed in HOOKS else "f",seed,seed)
            +"\n".join(("L_%x:;"%a if a in T else "")+x for a,x in out)+"}"),len(B)
HOOKS=[int(l.split()[0],16) for l in open(paths.HERE+r"\hooks.txt") if l.strip() and l[0]!="#"]
assert all(h in funcs for h in HOOKS),[hex(h) for h in HOOKS if h not in funcs]
why=collections.defaultdict(list); F=[]; total=0
for s in sorted(funcs):
    try: t,n=function(s); F.append((s,t)); total+=n
    except (Unsupported,KeyError) as e: why[str(e)].append(hex(s))
print("functions lifted %d of %d, instructions emitted %d"%(len(F),len(funcs),total))
for k,v in sorted(why.items(),key=lambda z:-len(z[1])): print("  not lifted:",k,len(v),v[:6])
print("direct call targets without a function: %d %s"%(len(unres),[hex(a) for a in list(unres)[:8]]))
open(d+r"\decl.h","w").write("".join("void f_%x(CPU*);\n"%s for s in sorted(funcs|set(thunks)))+"".join("void o_%x(CPU*);\n"%s for s in HOOKS))
K=160; import hashlib; src=[]; hd=hashlib.md5((open(paths.HERE+r"\runtime\rt.h").read()+"v1").encode()).hexdigest()
try: old=json.load(open(d+r"\gen_hash.json"))
except Exception: old={}
new={}
def put(name,t):
    p=d+"\\"+name; h=hashlib.md5((hd+t).encode()).hexdigest(); new[name]=h
    if old.get(name)!=h or not os.path.exists(p[:-2]+".obj"): open(p,"w").write(t); src.append(p)
for i in range(0,len(F),K): put("gen_%03d.c"%(i//K),'#include "rt.h"\n'+"\n".join(t for _,t in F[i:i+K])+"\n")
put("gen_hooks.c",'#include "rt.h"\ntypedef struct{u32 a;FN orig;FN*now;}HOOK;\n'+"".join("FN h_%x;void f_%x(CPU*c){if(h_%x)h_%x(c);else o_%x(c);}\n"%(a,a,a,a,a) for a in HOOKS)+"const HOOK hooks[]={"+",".join("{0x%xu,o_%x,&h_%x}"%(a,a,a) for a in HOOKS)+"};const int n_hooks=%d;\n"%len(HOOKS))
env=paths.msvc()
cc=[paths.llvm("clang-cl")]+paths.CFLAGS
def comp(f): r=subprocess.run(cc+[f]+paths.to(f[:-2]+".obj"),env=env,cwd=d,capture_output=True,text=True); return f,r.returncode,r.stdout+r.stderr
print("generated %d C files, %.1f MB"%(len(src),sum(map(os.path.getsize,src))/1e6),flush=True); t=time.time()
res=[]
with cf.ThreadPoolExecutor(os.cpu_count() or 4) as p:
    for j in cf.as_completed([p.submit(comp,f) for f in src]): res.append(j.result()); print("compiled %d of %d"%(len(res),len(src)),flush=True)
err=[x for x in res if x[1]]; print("compiled in %.0f s, failed files %d, object code %.1f MB"%(time.time()-t,len(err),sum(map(os.path.getsize,glob.glob(d+r"\gen_*.obj")))/1e6))
E=collections.Counter(re.sub(r"'[^']*'","'..'",l.split("error: ",1)[1]) for x in err for l in x[2].splitlines() if "error: " in l); print(E.most_common(8))
for x in err[:2]: print(os.path.basename(x[0]),"\n".join(l[:300] for l in x[2].splitlines()[:6]))
if not err: json.dump(new,open(d+r"\gen_hash.json","w"))
raise SystemExit(1 if err or why or unres else 0)

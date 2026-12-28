"""Strict code discovery: trusted seeds first, then speculative seeds that must decode cleanly and not overlap."""
import pefile,capstone,struct,re,collections,json
import paths
pe=pefile.PE(paths.original()); base=pe.OPTIONAL_HEADER.ImageBase
img=pe.get_memory_mapped_image(); tx=pe.sections[0]
T0=base+tx.VirtualAddress; T1=T0+min(tx.Misc_VirtualSize,tx.SizeOfRawData); code=bytes(img[T0-base:T1-base])
iat={i.address:(e.dll.decode().lower(),i.name.decode() if i.name else "#%d"%i.ordinal) for e in pe.DIRECTORY_ENTRY_IMPORT for i in e.imports}
u32=lambda va: struct.unpack_from("<I",img,va-base)[0]
md=capstone.Cs(capstone.CS_ARCH_X86,capstone.CS_MODE_32)
RARE={"les","lds","enter","ljmp","lcall","retf","cli","sti","in","out","insb","insd","outsb","outsd","bound","arpl","pushal","popal","into","hlt","aaa","aas","daa","das","aam","aad","salc","int1","iretd","rcr","rcl","xlatb","loopne"}
ins={}; own=bytearray(T1-T0); tables={}; funcs=set(); indirect={}; rejected=collections.Counter()
def decode(a):
    for x in md.disasm_lite(code[a-T0:a-T0+16],a,1): return x[1],x[2],x[3]
def table(a,o,new):
    q=re.search(r"\[(\w+)\*4 (\+|-) (0x[0-9a-f]+)\]",o)
    if not q or q.group(2)=="-": return None
    t=int(q.group(3),16); L=[]
    while T0<=t+4*len(L)<T1-3 and len(L)<1024:
        p=t+4*len(L); v=u32(p)
        if not T0<=v<T1 or p in ins or p in new or (L and any(p==b for b in L)): break
        L.append(v)
    return (t,L) if L else None
bytetab={}; unsure={}; clash=[]
def lookups(new):
    """Lookup data that sits between functions: byte or word tables read as [reg + address], sized by the range check before them."""
    A=sorted(new); R=[]
    for i,a in enumerate(A):
        n,m,o=new[a]
        if m in("jmp","call","lea"): continue
        q=re.search(r"(byte|word|dword|qword) ptr \[(\w+)(?:\*(\d))? \+ (0x[0-9a-f]+)\]",o)
        if not q or not T0<=int(q.group(4),16)<T1: continue
        t=int(q.group(4),16); z={"byte":1,"word":2,"dword":4,"qword":8}[q.group(1)]; c=None
        for b in reversed(A[max(0,i-12):i]):
            k=re.fullmatch(r"(?:\w+|(?:byte|word|dword) ptr \[.+\]), (0x[0-9a-f]+|\d+)",new[b][2]) if new[b][1]=="cmp" else None
            if k: c=int(k.group(1),0)+1; break
        if c and c<=256: R.append((a,t,c*z)); bytetab[t]=max(bytetab.get(t,0),c*z)
        else: unsure[a]=(m,o)
    return R
def walk(seed,strict):
    new={}; tab={}; cal=set(); ind={}; mine=set(); work=[seed]
    while work:
        a=work.pop()
        while a not in ins and a not in new:
            if not T0<=a<T1: return "leaves code"
            g=decode(a)
            if not g: return "undecodable"
            n,m,o=g
            if strict and (m in RARE or (m=="add" and o=="byte ptr [eax], al")): return "implausible instruction"
            r=range(a-T0,a-T0+n)
            if any(own[i] or i in mine for i in r if i<len(own)): return "overlaps known code"
            mine.update(r); new[a]=g; nx=a+n
            if m in("ret","retf","int3","hlt"): break
            if m=="jmp":
                if o.startswith("0x"): a=int(o,16); continue
                t=table(a,o,new)
                if t: tab[a]=t; work+=t[1]; mine.update(range(t[0]-T0,t[0]-T0+4*len(t[1])))
                else: ind[a]=o
                break
            if m=="call" and o.startswith("0x"): cal.add(int(o,16))
            elif (m[0]=="j" or m.startswith("loop")) and o.startswith("0x"): work.append(int(o,16))
            a=nx
    for a,t,n in lookups(new):
        if any(own[i] and (T0+i) in ins for i in range(t-T0,t-T0+n)): clash.append((hex(a),hex(t),n))
        mine.update(range(t-T0,min(t-T0+n,len(own))))
    ins.update(new); tables.update(tab); indirect.update(ind); funcs.add(seed)
    for i in mine: own[i]=1
    return cal
def run(seeds,strict,label):
    q=collections.deque(sorted(seeds)); done=set(); ok=0
    while q:
        s=q.popleft()
        if s in done or not T0<=s<T1: continue
        done.add(s)
        if s in ins: funcs.add(s); continue
        r=walk(s,strict)
        if isinstance(r,str): rejected[label+": "+r]+=1; continue
        ok+=1; q.extend(r)
    print("%-28s accepted %5d, instructions %d, covered %.2f%%"%(label,ok,len(ins),100*sum(own)/len(own)))
# start addresses that a separate analysis with Ghidra had found; addresses only, the code itself comes from the program file
G={int(l,16) for l in open(paths.HERE+r"\functions.txt") if l.strip()}
run({base+pe.OPTIONAL_HEADER.AddressOfEntryPoint}|{base+s.address for s in pe.DIRECTORY_ENTRY_EXPORT.symbols},False,"entry and exports")
run(G,True,"listed functions")
def pointers():
    P=set()
    for s in pe.sections[1:3]:
        d=img[s.VirtualAddress:s.VirtualAddress+min(s.Misc_VirtualSize,s.SizeOfRawData)]
        P|={v for (v,) in struct.iter_unpack("<I",d[:len(d)&~3]) if T0<=v<T1}
    for a,(n,m,o) in ins.items():
        if m in("push","mov"):
            for h in re.findall(r"(?:^|, )(0x[0-9a-f]{6})$",o):
                if T0<=int(h,16)<T1: P.add(int(h,16))
    return P
def gapstarts():
    S=set(); i=0
    while i<len(own):
        if own[i]: i+=1; continue
        j=i
        while j<len(own) and not own[j]: j+=1
        k=i
        while k<j and code[k] in (0x90,0xcc,0x00): k+=1
        if k<j and ((T0+k)%16==0 or code[k:k+2]==b"\xff\x25"): S.add(T0+k)
        for q in range((i+15)&~15,j,16):
            if q and code[q-1] in (0x90,0xcc,0xc3,0x00) and code[q] not in (0x90,0xcc,0x00): S.add(T0+q)
        i=j
    return S
for p in range(6):
    n=len(ins); run({v for v in pointers() if v%16==0},True,"aligned pointers, pass %d"%p); run(gapstarts(),True,"gap starts, pass %d"%p)
    if len(ins)==n: break
run(pointers(),True,"unaligned pointers, last")
run(gapstarts(),True,"gap starts, last")
print("rejected",dict(rejected))
gaps=[]; i=0
while i<len(own):
    if own[i]: i+=1; continue
    j=i
    while j<len(own) and not own[j]: j+=1
    g=code[i:j].strip(b"\x90\xcc\x00")
    if len(g)>=4: gaps.append((len(g),hex(T0+i),g[:16].hex()))
    i=j
print("remaining gaps %d, %d bytes: %s"%(len(gaps),sum(g[0] for g in gaps),sorted(gaps,reverse=True)[:14]))
H=collections.Counter(m for _,m,_ in ins.values()); print("functions %d, mnemonics %d, jump tables %d"%(len(funcs),len(H),len(tables)))
print("rare left",[(hex(a),m,o) for a,(n,m,o) in sorted(ins.items()) if m in RARE or m in("cpuid","rdtsc","pushfd","sahf","std")])
thunk={a:iat[int(o[11:-1],16)] for a,(n,m,o) in ins.items() if m=="jmp" and re.fullmatch(r"dword ptr \[0x[0-9a-f]+\]",o) and int(o[11:-1],16) in iat}
print("import thunks",len(thunk)); un={a:o for a,o in indirect.items() if a not in thunk}; print("other indirect jumps",len(un),[(hex(a),o) for a,o in sorted(un.items())][:40])
name={a:n for a,(d,n) in thunk.items()}
def users(sym):
    T={a for a,n in name.items() if n==sym}; I={k for k,(d,n) in iat.items() if n==sym}
    return [a for a,(n,m,o) in ins.items() if any(hex(t) in o for t in T|I) and a not in T]
for s in ("_except_handler3","__CxxFrameHandler","_CxxThrowException","_setjmp3","longjmp","CreateThread","_beginthread","_beginthreadex","timeSetEvent"):
    x=sorted(users(s)); print("%-20s %d %s"%(s,len(x),[hex(a) for a in x[:8]]))
missing=sorted({int(o,16) for a,(n,m,o) in ins.items() if m=="call" and o.startswith("0x")}-set(ins))
print("direct call targets still missing",[hex(x) for x in missing])
al=[(l,a,h) for l,a,h in gaps if int(a,16)%16==0]; print("aligned gaps left %d, %d bytes %s"%(len(al),sum(x[0] for x in al),sorted(al,reverse=True)[:8]))
print("lookup tables %d, %d bytes; clashes %s; unsized %d %s"%(len(bytetab),sum(bytetab.values()),clash[:10],len(unsure),[(hex(a),)+v for a,v in sorted(unsure.items())][:25]))
json.dump({"text":[T0,T1],"ins":{str(a):v for a,v in ins.items()},"funcs":sorted(funcs),"tables":{str(a):v for a,v in tables.items()},"thunks":{str(a):v for a,v in thunk.items()},"indirect":{str(a):o for a,o in un.items()}},open(paths.BUILD+r"\discovery.json","w"))

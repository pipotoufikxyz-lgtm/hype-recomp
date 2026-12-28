"""Start a new game directly in each level, play with random keys on a private desktop, and report what happened.
   python tests\\level_sweep.py <seconds per level> <games at the same time> [levels...]"""
import subprocess,sys,random,re,os,glob,concurrent.futures as cf
w=os.path.dirname(os.path.dirname(os.path.abspath(__file__))); cwd=os.environ.get("SWEEP_CWD") or glob.glob(w+r"\game\Languages\*\Gamedata")[0][:-9]
L=[x for x in os.listdir(cwd+r"\Gamedata\World\Levels") if os.path.isdir(cwd+r"\Gamedata\World\Levels\\"+x)]
sec=float(sys.argv[1]); par=int(sys.argv[2]); pick=sys.argv[3:] or L
def keys(seed):
    r=random.Random(seed); K=["240:1c:6"]; f=520
    while f<sec*60+200:
        c=r.choice(["c8","c8","c8","c8","cb","cd","d0","39","39","1d","2d","3a","2a"]); n=r.choice([8,25,50]); K.append("%d:%s:%d"%(f,c,n))
        if c in("cb","cd","39","1d") and r.random()<.6: K.append("%d:c8:%d"%(f,n))
        f+=n+r.choice([3,10])
    return ",".join(K[:250])
def one(l):
    r=subprocess.run([sys.executable,w+r"\tests\hidden_run.py","--exe",os.environ.get("SWEEP_EXE","Hype_recomp.exe"),"--cwd",cwd,"--time",str(sec),"--shots","150","--tag","lv_"+l,"--keys",keys(l+os.environ.get("SWEEP_SEED","")),"--log","4000","--set","HYPE_LEVEL="+l]+sum([["--set",x] for x in os.environ.get("SWEEP_SET","").split()],[]),capture_output=True,text=True)
    return l,r.stdout+r.stderr
bad=0
with cf.ThreadPoolExecutor(par) as p:
    for l,o in p.map(one,pick):
        t=re.findall(r"t=.*",o); e=[x for x in o.splitlines() if re.search(r"ended by|STOP|CRASH|HANG|trap at|unknown guest|null pointer|not a known|crash address|missing",x)]
        work=re.findall(r"work ([\d.]+) ms",o) or re.findall(r"second, ([\d.]+) ms",o); last=t[-1] if t else "no start"
        over=len(re.findall(r"(?m)^picture ",o)); tail=[x for x in o.splitlines() if x.startswith(("frame ","picture "))][-1:]; held=bool(tail) and tail[0].startswith("picture ")
        e+=['froze: no frames in the last 5 seconds'] if ' 0.0 fps' in last and not e and not held else []; bad+=bool(e); print("%-10s %s | %s | work ms %s"%(l,"FAIL" if e else "ok  ",last," ".join(work[-3:])),"| game over x%d"%over if over else "",*["\n      "+x[:170] for x in e[:4]],flush=True)
print("levels with problems:",bad,"of",len(pick))

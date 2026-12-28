"""Run the recompiled game on a private desktop with scripted keys, so testing never touches the user's screen or keyboard."""
import ctypes as C,ctypes.wintypes as W,os,sys,time,subprocess,glob,argparse,pefile
w=os.path.dirname(os.path.dirname(os.path.abspath(__file__))); g=w+r"\game"; iso=next(iter(glob.glob(w+r"\disc\*.iso")),"")
langs=[os.path.dirname(x) for x in glob.glob(g+r"\Languages\*\Gamedata")]
P=argparse.ArgumentParser(); P.add_argument("--exe",default="Hype_recomp.exe"); P.add_argument("--keys",default=""); P.add_argument("--time",type=float,default=30)
P.add_argument("--shots",type=int,default=0); P.add_argument("--tag",default="h"); P.add_argument("--log",type=int,default=60); P.add_argument("--cwd",default=langs[0] if langs else "",help="folder of the language version, by default the first one in game\\Languages"); P.add_argument("--visible",action="store_true"); P.add_argument("--set",action="append",default=[]); P.add_argument("--cmd",default="",help="run this command line instead of --exe"); P.add_argument("--post",default="",help="seconds:virtual key, posted to the window as a key press"); P.add_argument("--close",type=float,default=0,help="close the game window after this many seconds"); P.add_argument("--nodisc",action="store_true")
a=P.parse_args()
if a.cmd=="launcher": a.cmd='cmd /c ""%s\\Play Hype.cmd""'%g
ps=lambda c: subprocess.run(["powershell","-NoProfile","-Command",c],capture_output=True,text=True).stdout.strip()
if not a.nodisc and iso and ps("(Get-DiskImage '%s').Attached"%iso)!="True": ps("Mount-DiskImage -ImagePath '%s' -Access ReadOnly"%iso); time.sleep(2)
k=C.WinDLL("kernel32",use_last_error=True); u=C.WinDLL("user32",use_last_error=True)
class SI(C.Structure): _fields_=[("cb",W.DWORD),("r",W.LPWSTR),("desk",W.LPWSTR),("title",W.LPWSTR)]+[(n,W.DWORD) for n in ("x","y","xs","ys","xc","yc","fa","flags")]+[("show",W.WORD),("r2",W.WORD),("r3",C.c_void_p),("i",W.HANDLE),("o",W.HANDLE),("e",W.HANDLE)]
class PI(C.Structure): _fields_=[("p",W.HANDLE),("t",W.HANDLE),("pid",W.DWORD),("tid",W.DWORD)]
class PM(C.Structure): _fields_=[("cb",W.DWORD),("pf",W.DWORD)]+[(n,C.c_size_t) for n in ("pw","ws","a","b","c","d","pfu","ppfu")]
u.CreateDesktopW.restype=W.HANDLE; u.CreateDesktopW.argtypes=[W.LPCWSTR,C.c_void_p,C.c_void_p,W.DWORD,W.DWORD,C.c_void_p]
desk=None
if not a.visible: desk=u.CreateDesktopW("hype_test",None,None,0,0x10000000,None); assert desk,C.get_last_error()
out=w+r"\build\shots\%s"%a.tag; LOG=out+r"\recomp.log"; os.makedirs(out,exist_ok=True)
for f in glob.glob(out+r"\*"): os.remove(f)
env=dict(os.environ,__COMPAT_LAYER="RunAsInvoker",HYPE_QUIET="1",HYPE_MOVIES="0",HYPE_LOG=LOG,HYPE_KEYS=a.keys or "9999999:1:1")
if a.shots: env["HYPE_SHOTS"]="%s,%d"%(out,a.shots)
for x in a.set: n,v=x.split("=",1); env[n]=v
eb=C.create_unicode_buffer("\0".join("%s=%s"%q for q in env.items())+"\0\0"); si=SI(); si.cb=C.sizeof(si); si.desk=None if a.visible else "hype_test"; pi=PI()
k.CreateProcessW.argtypes=[W.LPCWSTR,W.LPWSTR,C.c_void_p,C.c_void_p,W.BOOL,W.DWORD,C.c_void_p,W.LPCWSTR,C.c_void_p,C.c_void_p]
assert k.CreateProcessW(None if a.cmd else g+"\\"+a.exe,C.create_unicode_buffer(a.cmd) if a.cmd else None,None,None,False,0x400,eb,a.cwd or g,C.byref(si),C.byref(pi)),C.get_last_error()
k.WaitForSingleObject.argtypes=[W.HANDLE,W.DWORD]; k.TerminateProcess.argtypes=[W.HANDLE,W.UINT]; k.GetExitCodeProcess.argtypes=[W.HANDLE,C.c_void_p]; k.GetProcessTimes.argtypes=[W.HANDLE]+[C.c_void_p]*4
k.ReadProcessMemory.argtypes=[W.HANDLE,C.c_void_p,C.c_void_p,C.c_size_t,C.c_void_p]; k.K32GetProcessMemoryInfo.argtypes=[W.HANDLE,C.c_void_p,W.DWORD]
A={s.name:0x400000+s.address for s in pefile.PE(g+r"\MaiDFXvr_bleu.exe").DIRECTORY_ENTRY_EXPORT.symbols if s.name}[b"HIE_gs_lCurrentFrame"]
def snap():
    q=[C.c_ulonglong() for _ in range(4)]; k.GetProcessTimes(pi.p,*[C.byref(z) for z in q]); v=C.c_uint32(); k.ReadProcessMemory(pi.p,A,C.byref(v),4,None); m=PM(); m.cb=C.sizeof(m); k.K32GetProcessMemoryInfo(pi.p,C.byref(m),m.cb)
    return time.perf_counter(),(q[2].value+q[3].value)/1e7,v.value,m.pfu/1e6
t0=time.time(); x=snap(); dead=False
def close():
    time.sleep(a.close or float(a.post.split(":")[0])); u.SetThreadDesktop.argtypes=[W.HANDLE]; u.SetThreadDesktop(desk); hs=[]
    cb=C.WINFUNCTYPE(W.BOOL,W.HWND,W.LPARAM)(lambda h,l:(hs.append(h),True)[1]); u.EnumDesktopWindows.argtypes=[W.HANDLE,C.c_void_p,W.LPARAM]; u.EnumDesktopWindows(desk,cb,0)
    for h in hs:
        p=W.DWORD(); u.GetWindowThreadProcessId(W.HWND(h),C.byref(p))
        if p.value==pi.pid and u.IsWindowVisible(W.HWND(h)) and a.post: print('key to window',hex(h),u.PostMessageW(W.HWND(h),0x100,int(a.post.split(':')[1],16),1),flush=True)
        elif p.value==pi.pid and u.IsWindowVisible(W.HWND(h)): print('closing window',hex(h),u.PostMessageW(W.HWND(h),0x10,0,0),flush=True)
if a.close or a.post:
    import threading; threading.Thread(target=close,daemon=True).start()
while time.time()-t0<a.time:
    if k.WaitForSingleObject(pi.p,5000)==0: dead=True; break
    y=snap(); s=y[0]-x[0]; print("t=%3.0f frame %d, %.1f fps, cpu %.0f%%, memory %.0f MB"%(time.time()-t0,y[2],(y[2]-x[2])/s,100*(y[1]-x[1])/s,y[3]),flush=True); x=y
e=W.DWORD(); k.GetExitCodeProcess(pi.p,C.byref(e))
print("ended by itself after %.0f s, code %#x"%(time.time()-t0,e.value) if dead else "still running, closed by the test")
if not dead: k.TerminateProcess(pi.p,0); k.WaitForSingleObject(pi.p,5000)
if a.cmd or a.exe.startswith("Hype_recomp"): print("== log"); print("\n".join(open(LOG,encoding="ascii",errors="backslashreplace").read().splitlines()[:a.log]))
S=sorted(glob.glob(out+r"\*.565"))
if S:
    import struct
    try: from PIL import Image
    except ImportError: Image=None
    if Image:
        n=min(12,len(S)); pick=[S[i*(len(S)-1)//max(1,n-1)] for i in range(n)]; sheet=Image.new("RGB",(4*400,((n+3)//4)*300))
        for i,f in enumerate(pick):
            im=Image.frombuffer("RGB",(640,480),open(f,"rb").read(),"raw","BGR;16",0,1); sheet.paste(im.resize((400,300)),((i%4)*400,i//4*300))
        sheet.save(w+r"\build\shots\%s.png"%a.tag); print("frames in sheet",[os.path.basename(f)[1:7] for f in pick])
    else: print("Pillow missing,",len(S),"raw frames")

# The CPU an app uses and the memory it holds (PSS) while it is used, by process, every so many seconds (300 unless given):
#   python3 use.py <where to write> <electron|native> [seconds]
# It finds the one of the two the end-to-end driver launched, the other beside it or not. See apps/desktop/e2e/longUse.spec.ts.
import os,sys,time,re
out=open(sys.argv[1],'w'); kind=sys.argv[2]; TICK=os.sysconf('SC_CLK_TCK')
def tree():
    ps={}
    for p in os.listdir('/proc'):
        if not p.isdigit(): continue
        try:
            st=open(f'/proc/{p}/stat').read(); name=st[st.index('(')+1:st.rindex(')')]; f=st[st.rindex(')')+2:].split()
            cmd=open(f'/proc/{p}/cmdline').read().replace('\0',' ')
            ps[int(p)]=(int(f[1]),name,(int(f[11])+int(f[12]))/TICK,cmd)
        except Exception: pass
    program=lambda p: os.path.basename(os.path.realpath(f'/proc/{p}/exe'))
    # Electron's first process, which a program of the end-to-end run's starts, or the native app's own.
    electron=lambda p,pp,cmd: program(p)=='electron' and '--type=' not in cmd and ps.get(pp,(0,'',0,''))[1] in ('node','bun','MainThread','sh')
    root=[p for p,(pp,n,c,cmd) in ps.items() if (electron(p,pp,cmd) if kind=='electron' else program(p)=='althar-native')]
    keep=set(root); grew=True
    while grew:
        grew=False
        for p,(pp,*_) in ps.items():
            if pp in keep and p not in keep: keep.add(p); grew=True
    r={}
    for p in keep:
        pp,n,c,cmd=ps[p]
        t=re.search(r'--type=(\S+)',cmd); u=re.search(r'--utility-sub-type=(\S+)',cmd)
        label=(u.group(1).split('.')[-1] if u else t.group(1)) if t else ('app' if p in root else ('fake-agent' if 'fakeAgent' in cmd else n))
        try: pss=sum(int(l.split()[1]) for l in open(f'/proc/{p}/smaps_rollup') if l.startswith('Pss:'))/1024
        except Exception: pss=0
        r[p]=(label,c,pss)
    return r
was={}; t0=time.time(); last=t0
while True:
    now=time.time(); r=tree(); by={}
    for p,(l,c,m) in r.items():
        a=by.setdefault(l,[0,0]); a[0]+=c-(was[p][1] if p in was else 0 if last!=t0 else c); a[1]+=m
    dt=max(now-last,1)
    print(f"{(now-t0)/60:5.1f} min cpu {sum(a[0] for a in by.values())/dt*100:5.1f}% mem {sum(a[1] for a in by.values()):6.0f} MB | "+', '.join(f"{l} {a[0]/dt*100:.1f}% {a[1]:.0f}" for l,a in sorted(by.items(),key=lambda x:-x[1][1])),file=out,flush=True)
    was=r; last=now; time.sleep(float(sys.argv[3]) if len(sys.argv)>3 else 300)

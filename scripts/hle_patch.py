#!/usr/bin/env python3
"""Ersetzt recompilierte Funktionskörper durch HLE-Trampoline (Namen aus symbols.csv).
Nur Namen, die die gcrecomp-Laufzeit kennt (lookup_os_func), werden gebunden; andere bleiben Original."""
import re,sys,glob
csv,outdir,skip=sys.argv[1],sys.argv[2],set(sys.argv[3:])
syms={}
for l in open(csv):
    l=l.strip()
    if not l or l[0]=='#': continue
    a,n=l.split(',',1); syms[int(a,16)]=n.strip()
done=0
for f in sorted(glob.glob(outdir+"/recomp_[0-9]*.cpp")):
    t=open(f).read(); o=t
    for a,n in syms.items():
        if n in skip: continue
        pat=re.compile(r"(void func_%08X\(PPCContext\* ctx, Memory\* mem\) \{\n).*?(\n\}\n)"%a,re.S)
        rep=r'\1    static gcrecomp::RecompiledFunc hle = gc_lookup_hle("%s");\n    hle(ctx, mem);\n    return;\2'%n
        t,c=pat.subn(rep,t,count=1); done+=c
    if t!=o:
        t=t.replace("namespace ta {","gcrecomp::RecompiledFunc gc_lookup_hle(const char* name);\nnamespace ta {",1)
        open(f,'w').write(t)
print("gepatcht:",done,"von",len(syms))

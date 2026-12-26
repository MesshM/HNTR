"""Compara el tiempo de grafica por programa (LARP_CARD_TIMES=1): virage-gpu.py NOMBRE..."""
import re,glob,sys,os
b=os.path.join(os.environ['APPDATA'],'app.messhm.hntr','benchmarks')
def load(n):
    f=glob.glob(f'{b}\\{n}\\2*\\victory.log')[0]
    t=[l for l in open(f,encoding='utf-8',errors='replace') if "the card's time by what ran" in l]
    t=[l for l in t if float(re.search(r'graphics queue ([\d.]+) ms',l)[1])>12]
    acc={}; q=[]
    for l in t:
        q.append(float(re.search(r'graphics queue ([\d.]+) ms',l)[1]))
        for it in l.split('longest stretch in ms): ',1)[1].split('; the draws of all pipelines')[0].split('; '):
            m=re.match(r'(.*) ([\d.]+) \(([\d.]+), ([\d.]+)\)',it)
            if m: acc[m[1]]=acc.get(m[1],0)+float(m[2])/len(t)
    return sum(q)/len(q),acc,len(t)
ns=sys.argv[1:]; R=[load(n) for n in ns]
print('cola grafica ms:',[f'{n}={r[0]:.2f} ({r[2]})' for n,r in zip(ns,R)])
ks=sorted({k for r in R for k in r[1]},key=lambda k:-max(r[1].get(k,0) for r in R))[:34]
for k in ks: print(' '.join(f'{r[1].get(k,0):6.2f}' for r in R),k[:105])

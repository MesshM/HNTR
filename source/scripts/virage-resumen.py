"""Resume las pasadas de virage-hntr.ps1: virage-resumen.py NOMBRE..."""
import json,glob,sys,os
b=os.path.join(os.environ['APPDATA'],'app.messhm.hntr','benchmarks')
for n in sys.argv[1:]:
    for f in glob.glob(f'{b}\\{n}\\2*\\run.json'):
        d=json.load(open(f,encoding='utf-8')); s=d.get('summary') or {}
        print(n,d.get('status'),d.get('reason') or '',{k:(round(v,2) if isinstance(v,(int,float)) else v) for k,v in s.items()})
        for p in d.get('passes',[]):
            q=p.get('summary') or {}; print('   ',p.get('name'),{k:round(v,2) for k,v in q.items() if isinstance(v,(int,float))})

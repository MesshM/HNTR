"""Resume los registros de medir-hntr.ps1: analiza-hntr.py CARPETA [nombres]"""
import re,sys,glob,os,statistics as st
b=sys.argv[1]
names=sys.argv[2:] or [os.path.basename(f)[:-4] for f in sorted(glob.glob(b+'/*.log'),key=os.path.getmtime)]
for n in names:
    rows=[];t=None
    for l in open(f'{b}/{n}.log',encoding='utf-8',errors='replace'):
        m=re.search(r'times between presents over (\d+) frames: .*?median ([\d.]+), 95th percentile ([\d.]+), 99th ([\d.]+), longest ([\d.]+)',l)
        if m: t=tuple(map(float,m.groups()))
        m=re.search(r'([\d.]+) fps, ([\d.]+) ms/frame \(([\d.]+) ms prep.*?, (\d+) draws/frame',l)
        if m and t and int(m[4])>=2500: rows.append((float(m[1]),*t[1:4],int(m[4]),float(m[3])))
    rows=rows[2:]
    if rows: print(f'{n:16} n={len(rows):2} fps={st.median(r[0] for r in rows):5.1f} med={st.median(r[1] for r in rows):5.1f} p95={st.median(r[2] for r in rows):5.1f} p99={st.median(r[3] for r in rows):5.1f} dibujos={st.median(r[4] for r in rows):.0f} prep={st.median(r[5] for r in rows):.1f}')
    else: print(n,'sin mundo')

# Lista os componentes de terceiros de cada pacote distribuido (ADR 0024).
# Uso: python scripts/licencas.py <raiz do repositorio> <arquivo de saida>
import json,subprocess,sys,collections
root=sys.argv[1]; out=sys.argv[2]
rows=set()
for t in ['x86_64-pc-windows-msvc','x86_64-unknown-linux-gnu','aarch64-linux-android']:
    m=json.loads(subprocess.run(['cargo','metadata','--format-version','1','--locked','--filter-platform',t],cwd=root,capture_output=True,check=True).stdout)
    ids={n['id'] for n in m['resolve']['nodes']}
    for p in m['packages']:
        if p['id'] in ids and p['source']: rows.add((p['name'],p['version'],p['license'] or 'ver '+str(p['license_file']),p['repository'] or ''))
npm=[('@fontsource/atkinson-hyperlegible-next','OFL-1.1'),('@tauri-apps/api','Apache-2.0 OR MIT'),('svelte','MIT')]
c=collections.Counter(r[2] for r in rows)
s='# Componentes de terceiros do MailFlow\n\nMailFlow é distribuído sob a GPL-3.0-only (arquivo LICENSE). Código-fonte: https://github.com/marciopvianna/MailFlow\n\n## Interface\n'+''.join(f'- {n}: {l}\n' for n,l in npm)+'\n## Rust (Windows, Linux e Android)\n'+''.join(f'- {n} {v}: {l} {r}\n' for n,v,l,r in sorted(rows))
open(out,'w',encoding='utf-8').write(s); print(len(rows)); print(c.most_common())

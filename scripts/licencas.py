# Lista os componentes de terceiros de cada pacote distribuido (ADR 0024).
# Uso: python scripts/licencas.py <raiz do repositorio> <arquivo de saida> [<SBOM CycloneDX>]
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
if len(sys.argv)>3:
    # Inventario para ferramentas de seguranca (CycloneDX 1.6). Versoes da interface: pnpm-lock.yaml.
    import re
    lock=open(root+'/pnpm-lock.yaml',encoding='utf-8').read()
    versao=lambda n: re.search(r"^  '?"+re.escape(n)+r"@([0-9][^':(]*)",lock,re.M).group(1)
    app=json.load(open(root+'/apps/desktop/src-tauri/tauri.conf.json',encoding='utf-8'))['version']
    def comp(tipo,n,v,l):
        p=f'pkg:{tipo}/{n.replace("@","%40")}@{v}'
        return {'type':'library','bom-ref':p,'name':n,'version':v,'purl':p,'licenses':[{'expression':l.replace('/',' OR ')}] if not l.startswith('ver ') else []}
    b={'bomFormat':'CycloneDX','specVersion':'1.6','version':1,
       'metadata':{'component':{'type':'application','bom-ref':'mailflow','name':'MailFlow','version':app,'licenses':[{'expression':'GPL-3.0-only'}]}},
       'components':[comp('npm',n,versao(n),l) for n,l in npm]+[comp('cargo',n,v,l) for n,v,l,_ in sorted(rows)]}
    json.dump(b,open(sys.argv[3],'w',encoding='utf-8'),ensure_ascii=False,indent=1)

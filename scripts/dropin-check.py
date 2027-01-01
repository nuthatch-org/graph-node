#!/usr/bin/env python3
"""Compare fixed-window PoI and entity rows from two stopped-at-window nodes."""
import argparse
import copy
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys
import urllib.request

START, END = 25350988, 25352987
SOURCE = 'Qmbsc6XQWbiv4DfLVfaNciScqYLyDWUYjWzrFBbzzmRsMB'
HEX = re.compile(r'0x[0-9a-f]{64}')


def require(ok, message):
    if not ok:
        raise ValueError(message)


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(',', ':'))


def compare(stock, candidate):
    for item in (stock, candidate):
        require(item['source'] == SOURCE, 'wrong source subgraph')
        require(item['start'] == START and item['end'] == END, 'wrong window')
        require(len(item['blocks']) == END - START + 1, 'incomplete block window')
        for number, block in zip(range(START, END + 1), item['blocks']):
            require(block['number'] == number, 'missing or unordered block')
            require(HEX.fullmatch(block['hash']) and HEX.fullmatch(block['poi']), 'invalid hash or PoI')
        require(item['tables'] and any(item['tables'].values()), 'empty entity snapshot')
    require(stock['deployment'] == candidate['deployment'], 'deployment mismatch')
    require(stock['blocks'] == candidate['blocks'], 'per-block PoI or hash mismatch')
    require(stock['tables'] == candidate['tables'], 'entity rows mismatch')


def sql(service, query):
    # libpq service names keep credentials out of argv and receipts.
    result = subprocess.run(['psql', f'service={service}', '-XAt', '-v',
                             'ON_ERROR_STOP=1', '-c', query], capture_output=True, text=True)
    require(result.returncode == 0, 'psql failed (diagnostics suppressed to protect credentials)')
    return result.stdout.strip()


def collect(service, endpoint, deployment, blocks):
    require(re.fullmatch(r'[A-Za-z0-9]+', deployment), 'invalid deployment CID')
    ns = sql(service, f"select name from public.deployment_schemas where subgraph='{deployment}'")
    require(re.fullmatch(r'sgd[0-9]+', ns), 'missing or ambiguous deployment schema')
    head_query = ("select block_number from subgraphs.head where id="
                  f"(select id from public.deployment_schemas where subgraph='{deployment}')")
    require(sql(service, head_query) == str(END), 'node must be paused at window end')
    rows = []
    for number, block_hash in enumerate(blocks, START):
        require(isinstance(block_hash, str) and HEX.fullmatch(block_hash), 'invalid block hash')
        query = ('{proofOfIndexing(subgraph:' + json.dumps(deployment) +
                 f',blockNumber:{number},blockHash:' + json.dumps(block_hash) + ')}')
        request = urllib.request.Request(endpoint, data=json.dumps({'query': query}).encode(),
                                         headers={'Content-Type': 'application/json'})
        with urllib.request.urlopen(request, timeout=30) as response:
            data = json.load(response)
        require(not data.get('errors'), 'status API returned errors')
        rows.append(dict(number=number, hash=block_hash, poi=data['data']['proofOfIndexing']))
    tables = {}
    names = sql(service, f"select tablename from pg_tables where schemaname='{ns}' "
                "and tablename not in ('poi2$', 'data_sources$') order by 1").splitlines()
    for name in names:
        quoted = '"' + name.replace('"', '""') + '"'
        raw = sql(service, f"select (to_jsonb(t)-'vid')::text from {ns}.{quoted} t")
        tables[name] = sorted(canonical(json.loads(line)) for line in raw.splitlines())
    require(sql(service, head_query) == str(END), 'node advanced during collection')
    return dict(source=SOURCE, deployment=deployment, start=START, end=END, blocks=rows, tables=tables)


def self_test():
    fixture = dict(source=SOURCE, deployment='fixture', start=START, end=END,
                   blocks=[dict(number=n, hash='0x'+'1'*64, poi='0x'+'2'*64)
                           for n in range(START, END+1)], tables={'token': ['{"id":"a"}']})
    compare(fixture, copy.deepcopy(fixture))
    print('PASS identical complete snapshots')
    for fault in ('poi', 'entity', 'missing', 'empty', 'deployment'):
        bad = copy.deepcopy(fixture)
        if fault == 'poi':
            bad['blocks'][10]['poi'] = '0x'+'3'*64
        elif fault == 'entity':
            bad['tables']['token'] = ['{"id":"b"}']
        elif fault == 'missing':
            bad['blocks'].pop()
        elif fault == 'empty':
            bad['tables'] = {}
        else:
            bad['deployment'] = 'different'
        try:
            compare(fixture, bad)
        except ValueError:
            print(f'PASS rejected planted {fault} mismatch')
        else:
            raise AssertionError(f'accepted {fault}')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--self-test', action='store_true')
    for name in ('stock-service', 'candidate-service', 'stock-status', 'candidate-status',
                 'deployment', 'blocks', 'stock-bin', 'candidate-bin', 'output'):
        parser.add_argument('--'+name)
    args = parser.parse_args()
    if args.self_test:
        self_test()
        return
    require(all(v for k, v in vars(args).items() if k != 'self_test'), 'all connection, binary and output arguments required')
    out = Path(args.output)
    out.mkdir(exist_ok=False)
    versions = {}
    for label in ('stock', 'candidate'):
        binary = Path(getattr(args, label+'_bin')).resolve()
        version = subprocess.run([str(binary), '--version'], capture_output=True, text=True, check=True).stdout.strip()
        if label == 'stock':
            require(re.search(r'\b0\.45\.0\b', version), 'stock must be v0.45.0')
        versions[label] = dict(version=version, sha256=hashlib.sha256(binary.read_bytes()).hexdigest())
    blocks = json.loads(Path(args.blocks).read_text())
    require(isinstance(blocks, list) and len(blocks) == END-START+1, 'need exactly 2000 ordered block hashes')
    snapshots = []
    for label in ('stock', 'candidate'):
        snapshot = collect(getattr(args, label+'_service'), getattr(args, label+'_status'), args.deployment, blocks)
        (out / (label+'.json')).write_text(canonical(snapshot)+'\n')
        snapshots.append(snapshot)
    compare(*snapshots)
    (out / 'receipt.json').write_text(canonical(dict(result='PASS', binaries=versions,
        start=START, end=END, deployment=args.deployment))+'\n')
    print('PASS 2000 per-block PoIs and all entity version rows')


if __name__ == '__main__':
    try:
        main()
    except Exception:
        print('FAIL drop-in check; check inputs and service availability (details suppressed)', file=sys.stderr)
        sys.exit(1)

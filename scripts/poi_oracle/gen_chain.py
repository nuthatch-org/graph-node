#!/usr/bin/env python3
"""Deploy Token on a fresh anvil and fill it with blocks of Transfer logs.

Usage: gen_chain.py RPC_URL BYTECODE BLOCKS EVENTS_PER_BLOCK
Prints: ADDRESS START_BLOCK END_BLOCK
"""
import json
import sys
import time
import urllib.request

url, code, blocks, events = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4])


def rpc(method, *params):
    body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    req = urllib.request.Request(url, body.encode(), {"content-type": "application/json"})
    with urllib.request.urlopen(req, timeout=60) as res:
        out = json.load(res)
    if "error" in out:
        raise RuntimeError(f"{method}: {out['error']}")
    return out["result"]


def receipt(tx):
    for _ in range(20000):
        r = rpc("eth_getTransactionReceipt", tx)
        if r:
            if r["status"] != "0x1":
                raise RuntimeError(f"transaction {tx} reverted")
            return r
        time.sleep(0.001)
    raise RuntimeError(f"no receipt for {tx}")


sender = rpc("eth_accounts")[0]
deploy = receipt(rpc("eth_sendTransaction", {"from": sender, "data": code}))
address = deploy["contractAddress"]
start = int(deploy["blockNumber"], 16)

# batch(uint256,uint256), selector from `cast sig`
selector = "0x" + sys.argv[5]
end = start
for seed in range(blocks):
    data = selector + f"{seed:064x}{events:064x}"
    tx = rpc(
        "eth_sendTransaction",
        {"from": sender, "to": address, "data": data, "gas": hex(100000 + 5000 * events)},
    )
    # Wait for each block, or anvil may mine two transactions together under load.
    end = int(receipt(tx)["blockNumber"], 16)
if end - start != blocks:
    raise RuntimeError(f"expected one block per transaction, got {end - start} for {blocks}")

# Push the event blocks behind the reorg threshold so they sync as final blocks.
rpc("anvil_mine", "0x100")
print(address, start, end)

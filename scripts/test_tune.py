import unittest
from unittest.mock import patch

from tune import decide, gate, END


class TuneTests(unittest.TestCase):
    def setUp(self):
        self.profile = dict(host=dict(memory_mb=8192, threads=4, nvme=False),
                            postgres=dict(max_connections="200"),
                            rpc=dict(status="ok", latency_ms=80),
                            deployments=[], native_marker=True)

    def test_fixed_profile(self):
        result = decide(self.profile)
        self.assertEqual(result, decide(self.profile))
        self.assertEqual(result["env"], {
            "STORE_CONNECTION_POOL_SIZE": 8, "ETHEREUM_POLLING_INTERVAL": 5000,
            "GRAPH_QUERY_CACHE_MAX_MEM": 256, "GRAPH_ETHEREUM_MAX_BLOCK_RANGE_SIZE": 1000,
            "GRAPH_STORE_WRITE_BATCH_MEMOIZE": "true"})
        self.assertEqual(result["postgres"], dict(shared_buffers="2048MB", work_mem="5MB",
                                                  effective_io_concurrency=16))

    @patch("tune.sp.check_output")
    def test_adviser(self, run):
        decide(self.profile, "model")
        run.assert_not_called()
        self.profile["rpc"]["status"] = "unavailable"
        run.return_value = '{"GRAPH_NATIVE_HANDLERS":true,"polling_ms":1}'
        env = decide(self.profile, "model")["env"]
        self.assertNotIn("GRAPH_NATIVE_HANDLERS", env)
        self.assertEqual(env["ETHEREUM_POLLING_INTERVAL"], 10000)
        run.return_value = '{"polling_ms":15000}'
        self.assertEqual(decide(self.profile, "model")["env"]["ETHEREUM_POLLING_INTERVAL"], 15000)

    def test_slow_or_call_heavy(self):
        self.profile["deployments"] = [dict(handlers={"callHandlers": 1})]
        self.assertEqual(decide(self.profile)["env"]["GRAPH_ETHEREUM_MAX_BLOCK_RANGE_SIZE"], 500)
        self.profile["deployments"] = []
        self.profile["rpc"] = dict(status="429", latency_ms=None)
        self.assertEqual(decide(self.profile)["env"]["ETHEREUM_POLLING_INTERVAL"], 10000)
        self.profile["postgres"]["max_connections"] = "16"
        with self.assertRaises(ValueError):
            decide(self.profile)

    def test_gate(self):
        runs = {k: dict(end=END, hash="0x"+"1"*64, poi="0x"+"2"*64)
                for k in ("stock", "baseline", "tuned")}
        self.assertTrue(gate(runs))
        for change in (dict(end=END-1), dict(hash="0x"+"3"*64), dict(poi="0x"+"4"*64), dict(poi=None)):
            self.assertFalse(gate({**runs, "tuned": {**runs["tuned"], **change}}))
        self.assertFalse(gate({k: {**v, "poi": None} for k, v in runs.items()}))

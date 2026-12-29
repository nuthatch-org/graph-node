import unittest
from unittest.mock import patch

from tune import decide, gate, END, INGESTOR, BASE, BASE_POI, check_load, probe, rollback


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
            INGESTOR: 16, "GRAPH_ENTITY_CACHE_SIZE": 131072,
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

    def test_block_range_respects_rpc_limit(self):
        def blocks():
            return decide(self.profile)["env"]["GRAPH_ETHEREUM_MAX_BLOCK_RANGE_SIZE"]

        # Unconstrained NVMe host, unknown RPC: stay under the keyless 1500 cap.
        self.profile["host"] = dict(memory_mb=65536, threads=32, nvme=True)
        self.assertEqual(blocks(), 1000)
        for limit, expected in ((1500, 1000), (2000, 2000), (10000, 2000), (800, 800), (100, 100)):
            self.profile["rpc"]["max_block_range"] = limit
            self.assertEqual(blocks(), expected)
        self.profile["deployments"] = [dict(handlers=dict(callHandlers=1, blockHandlers=0))]
        self.assertEqual(blocks(), 100)

    @patch("tune.sp.run")
    def test_failure_diagnostic_is_redacted(self, run):
        import subprocess, tempfile
        from tune import quick, write, Path

        def fail(command, stderr, **kwargs):
            stderr.write(b"noise hunter2\nError: timed out waiting for subgraph data\n")
            raise subprocess.CalledProcessError(1, command)

        run.side_effect = fail
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / ".quickstart").mkdir()
            write(root / ".quickstart/config.json",
                  dict(password="hunter2", rpc="https://rpc.invalid/v3/abc123"))
            (root / ".quickstart/node.log").write_text(
                "WARN Block range too large, url: https://rpc.invalid/v3/abc123, password=hunter2, "
                "Authorization: Bearer xyz987, key " + "k" * 40 + "\n")
            with self.assertRaises(RuntimeError) as raised:
                quick(root, "query")
        message = str(raised.exception)
        self.assertIn("quickstart query failed: Error: timed out", message)
        self.assertIn("Block range too large", message)
        for secret in ("hunter2", "abc123", "xyz987", "kkkk", "rpc.invalid"):
            self.assertNotIn(secret, message)

    def test_native_scope(self):
        target = dict(subgraph=BASE, handlers=dict(callHandlers=0, blockHandlers=0), eth_call_share=None)
        self.profile["deployments"] = [target]
        self.assertEqual(decide(self.profile)["env"]["GRAPH_NATIVE_HANDLERS"], BASE)
        self.profile["native_marker"] = False
        self.assertNotIn("GRAPH_NATIVE_HANDLERS", decide(self.profile)["env"])
        self.profile["native_marker"] = True
        self.profile["deployments"].append(dict(target, subgraph="derived"))
        self.assertNotIn("GRAPH_NATIVE_HANDLERS", decide(self.profile)["env"])

    def test_field_proof(self):
        runs = {k: dict(end=25352987, hash="0x"+"1"*64, poi=BASE_POI)
                for k in ("stock", "baseline", "tuned")}
        self.assertTrue(gate(runs, 25352987, BASE_POI))
        self.assertFalse(gate(runs, 25352987, "0x"+"2"*64))

    @patch("tune.os.getloadavg", return_value=(0, 0, 0))
    @patch.dict("tune.os.environ", BENCH_EXCLUSIVE_TOKEN="local")
    @patch("tune.Path.read_bytes")
    def test_flags(self, read, load):
        def flag(token):
            return b"token=" + token + b"\npid=123\nstarted=1798550000\n"

        for other in (flag(b"foreign"), flag(b"local-2"), flag(b"loca"), b"token=local \n", b"local\n",
                      b"pid=123\nstarted=1\n", flag(b"foreign") + flag(b"local")):
            read.side_effect = [other]
            with self.assertRaises(RuntimeError):
                check_load()
        read.side_effect = [FileNotFoundError(), flag(b"foreign")]
        with self.assertRaises(RuntimeError):
            check_load()
        read.side_effect = [flag(b"local"), FileNotFoundError()]
        self.assertEqual(list(check_load()["exclusive"].values()), ["owned", "absent"])
        read.side_effect = [flag(b"foreign")]
        with self.assertRaises(RuntimeError):
            check_load()

    @patch("tune.request")
    def test_local_model(self, request):
        self.profile["rpc"]["status"] = "rpc error"
        for answer, expected in [('{"polling_ms":15000}', 15000), ('false', 10000),
                                 ('{"polling_ms":15000,"other":true}', 10000), ('bad', 10000)]:
            import json
            request.return_value = json.dumps(dict(response=answer))
            self.assertEqual(decide(self.profile, "ollama")["env"]["ETHEREUM_POLLING_INTERVAL"], expected)

    @patch("tune.urllib.request.urlopen")
    def test_quota(self, urlopen):
        import urllib.error
        urlopen.side_effect = urllib.error.HTTPError("", 429, "", {
            "X-RateLimit-Limit": "60", "Retry-After": "5", "X-RateLimit-Reset": "private"}, None)
        self.assertEqual(probe("https://example.invalid")["quota"], {"ratelimit-limit": 60, "retry-after": 5})
        urlopen.assert_called_once()

    @patch("tune.pg_settings", return_value={"work_mem": "4096"})
    @patch("tune.digest")
    @patch("tune.quick")
    @patch("tune.snapshot", return_value={"poi": BASE_POI})
    @patch("tune.config", return_value={"tune_pg": {"work_mem": "4096"}})
    def test_operator_rollback(self, config, snapshot, quick, digest, settings):
        from tune import STOCK, Path
        digest.return_value = STOCK
        root = Path("missing-demo")
        rollback(root)
        self.assertEqual([call.args[1] for call in quick.call_args_list], ["prepare-rollback", "rollback"])
        settings.return_value = {"work_mem": "5120"}
        with self.assertRaises(RuntimeError):
            rollback(root)

    @patch("tune.sys.stdout.isatty", return_value=True)
    @patch.dict("tune.os.environ", {"NO_COLOR": ""}, clear=True)
    @patch("builtins.print")
    def test_terminal(self, output, tty):
        from tune import render, human
        from argparse import Namespace
        self.assertFalse(human(Namespace(json=True)))
        self.assertTrue(human(Namespace(json=False)))
        with patch.dict("tune.os.environ", CI="1"):
            self.assertFalse(human(Namespace(json=False)))
        render("decide", decide(self.profile))
        self.assertIn("BLOODRUST // DECIDE", output.call_args_list[0].args[0])
        self.assertNotIn("\033", str(output.call_args_list))
        self.assertEqual(output.call_args.args[0], "[ DONE ]")

    @patch("tune.request", return_value=b'deployment_host_fn_execution_time_count{deployment="demo",host_fn_name="ethereum_call"} 2\ndeployment_host_fn_execution_time_count{deployment="demo",host_fn_name="store_get"} 6')
    @patch("tune.time.sleep")
    @patch("tune.host", return_value={})
    @patch("tune.sql", side_effect=['{}', '[{"name":"sgd1","subgraph":"demo","raw_yaml":"dataSources: [{kind: file/ipfs}]"}]', '{}', '{}'])
    @patch.dict("tune.os.environ", TUNE_METRICS_URL="http://localhost/metrics")
    def test_external(self, sql, host, sleep, request):
        from tune import scan
        row = scan(None)["deployments"][0]
        self.assertEqual(row["ipfs_sources"], 1)
        self.assertEqual(row["eth_call_share"], .25)
        self.assertIn("estimated", row["share_source"])

    def test_base_manifest_is_not_audited_cid(self):
        from tune import base_fixture, unixfs_cid, Path
        import tempfile
        self.assertEqual(unixfs_cid(b"hello world\n"), "QmT78zSuBmuS4z925WZfrqQ1qHaJ56DQaTfyMUF7F8ff5o")
        data = b"features:\n  - grafting\ngraft:\n  block: 26990278\nspecVersion: 0.0.4\n"
        with tempfile.TemporaryDirectory() as tmp, patch("tune.BASE", unixfs_cid(data)):
            path = Path(tmp) / unixfs_cid(data)
            path.write_bytes(data)
            cid, fixture = base_fixture(Path(tmp))
            self.assertNotEqual(cid, path.name)
            self.assertIn(path.name, fixture["files"])
            path.write_bytes(b"corrupt")
            with self.assertRaises(RuntimeError):
                base_fixture(Path(tmp))


    @patch("tune.digest")
    @patch("tune.quick")
    def test_reject_unverified_apply(self, quick, digest):
        from tune import apply, write, Path
        import tempfile
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write(root / "receipt.json", {"accepted": False})
            write(root / "profile.json", self.profile)
            with self.assertRaises(RuntimeError):
                apply(root, root)
            quick.assert_not_called()

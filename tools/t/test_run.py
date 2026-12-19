"""tools/t/run.py: each configuration decides its engine, whatever the parent environment says."""
import importlib.util
import os
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("t_run", os.path.join(HERE, "run.py"))
run = importlib.util.module_from_spec(spec)
spec.loader.exec_module(run)


class ConfigEnv(unittest.TestCase):
    def test_a_parent_interpreter_flag_does_not_reach_the_jit_configuration(self):
        # The Wave's interpreter job exports SPARROW_CORE_INTERPRET=1 for the whole step.
        parent = {"PATH": "/bin", "SPARROW_CORE_INTERPRET": "1", "SPARROW_CORE_GC_STRESS": "1"}
        jit = run.config_env("sparrow", parent)
        interp = run.config_env("sparrow-interp", parent)
        self.assertNotIn("SPARROW_CORE_INTERPRET", jit)
        self.assertNotIn("SPARROW_CORE_GC_STRESS", jit)
        self.assertEqual(interp.get("SPARROW_CORE_INTERPRET"), "1")
        self.assertNotIn("SPARROW_CORE_GC_STRESS", interp)
        self.assertEqual(jit["PATH"], "/bin")

    def test_every_configuration_gets_exactly_its_own_switches(self):
        parent = {key: "parent" for key in run.OWNED}
        for config, (_, extra, _) in run.CONFIGS.items():
            env = run.config_env(config, parent)
            self.assertEqual({key: env[key] for key in run.OWNED if key in env}, extra, config)


class TimeoutScale(unittest.TestCase):
    def test_long_live_graphs_get_a_jit_stress_budget(self):
        for name, scale in (("op/split-while.ok", 20), ("lang/recursive-keys.ok", 5)):
            path = os.path.join(run.SUITE, name)
            self.assertEqual(run.timeout_scale(path, "sparrow-gc-stress"), scale)
            self.assertEqual(run.timeout_scale(os.path.relpath(path), "sparrow-gc-stress"), scale)
            self.assertEqual(run.timeout_scale(path, "sparrow"), 1)
            self.assertEqual(run.timeout_scale(path, "sparrow-interp-gc-stress"), 20)
            self.assertEqual(run.timeout_scale(path, "sparrow-tier-gc-stress"), 10)

    def test_other_files_keep_the_default_budget(self):
        for path in (os.path.join(run.SUITE, "op/other.ok"),
                     os.path.join(run.ROOT, "elsewhere/op/split-while.ok")):
            self.assertEqual(run.timeout_scale(path, "sparrow-gc-stress"), 1)


if __name__ == "__main__":
    unittest.main()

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


if __name__ == "__main__":
    unittest.main()

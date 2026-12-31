import unittest
from types import SimpleNamespace

from actions import inspect


class StackEffects(unittest.TestCase):
    def test_switch_and_every_stack_candidate_are_checked_in_gather_order(self):
        root = dict(m_GameObject={'m_PathID': 1}, m_Enabled=1)
        switch = dict(root, _switchEffect='transition', _effects=[{'effect': 'a'}, {'effect': ''}, {'effect': 'b'}])
        bundle = SimpleNamespace(name='test', roots={'path': 1}, hierarchy=lambda _: [2, 3], script=lambda _: True,
                                 types={2: 'Torappu.Battle.Effects.ParticleEffect',
                                        3: 'Torappu.Battle.Effects.SwitchableMultiEffectByBuffStackCnt'},
                                 trees={2: root, 3: switch})
        self.assertEqual(inspect(bundle, 'path', 'key')['children'], ['transition', 'a', 'b'])
        switch['_switchEffect'] = ''
        self.assertEqual(inspect(bundle, 'path', 'key')['children'], ['a', 'b'])
        switch['_effects'] = []
        with self.assertRaisesRegex(ValueError, 'named stack effects'):
            inspect(bundle, 'path', 'key')


if __name__ == '__main__':
    unittest.main()

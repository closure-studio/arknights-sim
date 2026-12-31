import unittest
from types import SimpleNamespace

from actions import inspect


class ActionEffects(unittest.TestCase):
    def test_buff_switch_gathers_its_named_hook(self):
        root = dict(m_GameObject={'m_PathID': 1}, m_Enabled=1)
        hook = dict(root, _hookEffect='enemy_dirctr_hit_01')
        bundle = SimpleNamespace(name='test', roots={'path': 1}, hierarchy=lambda _: [2, 3], script=lambda _: True,
                                 types={2: 'Torappu.Battle.Effects.ParticleEffect',
                                        3: 'Torappu.Battle.Effects.SwitchableWhenContainsBuff'},
                                 trees={2: root, 3: hook})
        self.assertEqual(inspect(bundle, 'path', 'key')['children'], ['enemy_dirctr_hit_01'])
        hook['_hookEffect'] = ''
        with self.assertRaisesRegex(ValueError, 'named hook effect'):
            inspect(bundle, 'path', 'key')

    def test_only_disabled_projectile_data_beside_a_projectile_effect(self):
        root = dict(m_GameObject={'m_PathID': 1}, m_Enabled=1)
        data = dict(root, m_Enabled=0)
        bundle = SimpleNamespace(name='test', roots={'path': 1}, hierarchy=lambda _: [2, 3], script=lambda _: True,
                                 types={2: 'Torappu.Battle.Effects.ProjectileEffect',
                                        3: 'Torappu.Battle.Effects.Data.EffectData_Projectile'},
                                 trees={2: root, 3: data})
        self.assertEqual(inspect(bundle, 'path', 'key')['children'], [])
        data['m_Enabled'] = 1
        with self.assertRaisesRegex(ValueError, 'unsupported component'):
            inspect(bundle, 'path', 'key')


    def test_only_a_finish_emitter_can_be_empty(self):
        root = dict(m_GameObject={'m_PathID': 1}, m_Enabled=1)
        types = {2: 'Torappu.Battle.Effects.EmptyEffect', 3: 'Torappu.Battle.Effects.OnFinishEmitter'}
        bundle = SimpleNamespace(name='test', roots={'path': 1}, hierarchy=lambda _: [2, 3], script=lambda _: True,
                                 types=types, trees={2: root, 3: dict(root, _effects=[], _preDelay=0)})
        self.assertEqual(inspect(bundle, 'path', 'key')['children'], [])
        types[3] = 'Torappu.Battle.Effects.OnPlayEmitter'
        with self.assertRaisesRegex(ValueError, 'immediate emitter'):
            inspect(bundle, 'path', 'key')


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

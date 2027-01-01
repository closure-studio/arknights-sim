import unittest
from unittest.mock import Mock
from types import SimpleNamespace

from actions import closure, inspect, prefab


class Incremental(unittest.TestCase):
    def test_existing_key_needs_no_scripts_or_parsing(self):
        bundles = Mock()
        bundles.index.holder = {prefab('key'): 'test'}
        old = {'key': dict(bundle='test', scripts=['EmptyEffect'], children=[])}
        self.assertEqual(closure(bundles, {'key'}, old, {}, {'test'}), old)
        bundles.scripts.assert_not_called()
        bundles.read.assert_not_called()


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

    def test_only_disabled_advanced_data(self):
        bundle = self.of('Data.EffectData_Advanced', m_Enabled=0)
        self.assertEqual(inspect(bundle, 'path', 'key')['children'], [])
        bundle.trees[3]['m_Enabled'] = 1
        with self.assertRaisesRegex(ValueError, 'unsupported component'):
            inspect(bundle, 'path', 'key')

    def of(self, name, **fields):
        root = dict(m_GameObject={'m_PathID': 1}, m_Enabled=1)
        return SimpleNamespace(name='test', roots={'path': 1}, hierarchy=lambda _: [2, 3], script=lambda _: True,
                               types={2: 'Torappu.Battle.Effects.EmptyEffect', 3: f'Torappu.Battle.Effects.{name}'},
                               trees={2: root, 3: dict(root, **fields)})

    def test_emitters_gather_children_even_if_conditional_or_delayed(self):
        self.assertEqual(inspect(self.of('OnFinishEmitter', _effects=[]), 'path', 'key')['children'], [])
        for name in ('OnPlayEmitter', 'OnPlayEmitterIf'):
            bundle = self.of(name, _effects=['walk', 'fly'], _preDelay=1)
            self.assertEqual(inspect(bundle, 'path', 'key')['children'], ['walk', 'fly'])
        for name, field, key in [('SwitchableEffectByModeIndex', '_optionalEffects', 'effectId'),
                                 ('SwitchableWhenContainsEquipment', '_equipmentEffectHookSchemas', 'hookEffectKey')]:
            bundle = self.of(name, **{field: [{key: 'a'}, {key: 'b'}]})
            self.assertEqual(inspect(bundle, 'path', 'key')['children'], ['a', 'b'])
            with self.assertRaisesRegex(ValueError, 'named'):
                inspect(self.of(name, **{field: [{key: ''}]}), 'path', 'key')

    def test_a_switch_by_face_gathers_every_named_candidate(self):
        fields = dict(_upEffect='up', _downEffect='', _leftEffect='left')
        name = 'SwitchableEffectByFaceDirection'
        self.assertEqual(inspect(self.of(name, **fields), 'path', 'key')['children'], ['up', 'left'])
        self.assertEqual(inspect(self.of('SwitchableRightEffect', _rightEffect='r'), 'path', 'key')['children'], ['r'])
        with self.assertRaisesRegex(ValueError, 'named direction effects'):
            inspect(self.of(name, _upEffect='', _downEffect='', _leftEffect=''), 'path', 'key')
        with self.assertRaisesRegex(ValueError, 'named right effect'):
            inspect(self.of('SwitchableRightEffect', _rightEffect=''), 'path', 'key')

    def test_a_switch_by_three_faces_needs_both_candidates(self):
        name = 'SwitchableThreeFaceEffect'
        self.assertEqual(inspect(self.of(name, _upEffect='up', _downEffect='down'), 'path', 'key')['children'], ['up', 'down'])
        with self.assertRaisesRegex(ValueError, 'both named face effects'):
            inspect(self.of(name, _upEffect='up', _downEffect=''), 'path', 'key')

    def test_the_grid_of_yu_gathers_its_named_child(self):
        name = 'YuS3EffectBehaviour'
        self.assertEqual(inspect(self.of(name, _effectEachGrid='g'), 'path', 'key')['children'], ['g'])
        with self.assertRaisesRegex(ValueError, 'named grid effect'):
            inspect(self.of(name, _effectEachGrid=''), 'path', 'key')
        sides = dict(_effectVerticalWhenAtWorldRight='r', _effectVerticalWhenAtWorldLeft='l', _effectWhenHorizontal='h',
                     _effectEdgeWhenHorizontalLeft='hl', _effectEdgeWhenHorizontalRight='hr',
                     _effectEdgeWhenVerticalWorldLeftUp='lu', _effectEdgeWhenVerticalWorldLeftDown='ld',
                     _effectEdgeWhenVerticalWorldRightUp='ru', _effectEdgeWhenVerticalWorldRightDown='rd')
        name = 'YuS3EffectWithEdgeBehaviour'
        self.assertEqual(inspect(self.of(name, **sides), 'path', 'key')['children'],
                         ['r', 'l', 'h', 'hl', 'hr', 'lu', 'ld', 'ru', 'rd'])
        with self.assertRaisesRegex(ValueError, 'named edge effects'):
            inspect(self.of(name, **(sides | dict(_effectWhenHorizontal=''))), 'path', 'key')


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

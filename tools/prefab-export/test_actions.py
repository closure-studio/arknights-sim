import hashlib
import io
import json
from pathlib import Path
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from actions import export, fnv1a64, inspect, prefab, render


class Incremental(unittest.TestCase):
    def setUp(self):
        tmp = TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.apk = self.root / 'test.apk'
        with ZipFile(self.apk, 'w'):
            pass
        self.actions = self.root / 'actions'
        self.actions.mkdir()
        self.sources = self.actions / 'sources.json'
        self.index = self.actions / 'effect_index.json'
        (self.root / 'schema.json').write_bytes(b'[]')
        (self.root / 'manifest.json').write_text(json.dumps(dict(resource='v', prefabs=[], schema=fnv1a64(b'[]'))))
        self.bundle = self.root / 'effects.ab'
        self.bundle.write_bytes(b'abc')
        (self.root / 'v.idx').write_bytes(b'idx')
        self.listing()
        pins = {f.name: [3, hashlib.sha256(f.read_bytes()).hexdigest()] for f in (self.bundle, self.root / 'v.idx')}
        self.rows = {k: dict(bundle='effects.ab', scripts=['EmptyEffect'], children=[]) for k in ('common_empty', 'known')}
        sources, index = render('v', pins, self.rows, {})
        self.sources.write_bytes(sources)
        self.index.write_bytes(index)
        self.holder = {prefab(k): 'effects.ab' for k in (*self.rows, 'new #1 ', 'parent', 'cycle')}
        self.enterContext(patch('bundles.Index', return_value=SimpleNamespace(holder=self.holder)))
        self.scripts = self.enterContext(patch('actions.Bundles.scripts', return_value={}))
        self.parse = self.enterContext(patch('actions.Bundle'))
        self.inspect = self.enterContext(patch('actions.inspect', side_effect=self.row))
        self.stdout = self.enterContext(patch('sys.stdout', new_callable=io.StringIO))
        self.enterContext(patch('sys.stderr', new_callable=io.StringIO))

    def listing(self):
        files = [self.bundle, self.root / 'v.idx']
        entries = [dict(name=f.name, abSize=f.stat().st_size, md5=hashlib.md5(f.read_bytes()).hexdigest()) for f in files]
        listing = dict(versionId='v', manifestName='v.idx', abInfos=entries)
        (self.root / 'hot_update_list.json').write_text(json.dumps(listing))

    def row(self, bundle, path, key):
        if key in ('parent', 'cycle'):
            return dict(bundle='effects.ab', scripts=['EmptyEffect', 'OnPlayEmitter'],
                        children=['absent' if key == 'parent' else key])
        return self.rows['known']

    def extend(self, *keys, **options):
        export(self.apk, self.root, self.root, keys, **options)

    def reject(self, reason, *keys):
        before = self.sources.read_bytes(), self.index.read_bytes()
        with self.assertRaisesRegex((ValueError, SystemExit), reason):
            self.extend(*keys)
        self.assertEqual(before, (self.sources.read_bytes(), self.index.read_bytes()))

    def test_existing_duplicate_and_new_key_in_same_bundle(self):
        self.extend('known', 'known')
        self.scripts.assert_not_called()
        self.parse.assert_not_called()
        self.assertIn('rules SHA-256', self.stdout.getvalue())
        self.extend('known', 'new #1 ', 'new #1 ')
        self.assertEqual([c.args[2] for c in self.inspect.call_args_list], ['new #1 '])
        first = self.sources.read_bytes(), self.index.read_bytes()
        self.assertIn('new #1 ', json.loads(first[1])['effects'])
        self.inspect.reset_mock()
        self.extend(verify=True)
        self.assertEqual([c.args[2] for c in self.inspect.call_args_list], ['common_empty', 'known', 'new #1 '])
        self.assertEqual(first, (self.sources.read_bytes(), self.index.read_bytes()))

    def test_other_resource(self):
        self.sources.write_bytes(self.sources.read_bytes().replace(b'"v"', b'"other"'))
        self.reject('version', 'known')

    def test_other_index_pin(self):
        (self.root / 'v.idx').write_bytes(b'new')
        self.listing()
        self.reject('v.idx: digest', 'known')

    def test_changed_bytes_even_with_updated_listing_reparse_all_then_refuse(self):
        self.bundle.write_bytes(b'xyz')
        self.reject('another version', 'known')
        self.listing()
        self.reject('digest differs', 'known')
        self.assertEqual([c.args[2] for c in self.inspect.call_args_list], list(self.rows))

    def test_wrong_local_or_listed_size(self):
        self.bundle.write_bytes(b'short')
        self.reject('another version', 'known')
        self.listing()
        self.reject('recorded size', 'known')

    def test_missing_bundle_preserves_old_only(self):
        self.bundle.unlink()
        self.extend('known')
        self.extend(verify=True)
        self.reject('new #1 .*effects.ab', 'new #1 ')
        self.parse.assert_not_called()

    def test_moved_unrequested_key(self):
        self.holder[prefab('known')] = 'other.ab'
        self.reject('recorded bundle', 'new #1 ')

    def test_tampered_row(self):
        self.sources.write_bytes(self.sources.read_bytes().replace(b'EmptyEffect', b'Unknown'))
        self.reject('unverified component', 'known')

    def test_tampered_index_and_noncanonical_bytes(self):
        original = self.index.read_bytes()
        self.index.write_bytes(original.replace(b'known', b'other'))
        self.reject('effect list differs', 'known')
        self.index.write_bytes(original + b' ')
        self.reject('existing rows', 'known')

    def test_all_refusals_including_cycle_and_child_are_reported_without_publishing(self):
        self.reject('(?s)absent: missing.*cycle: cycle.*missing: missing.*parent: refused child absent',
                    'new #1 ', 'parent', 'missing', 'cycle')

    def test_routing_is_checked_even_for_reused_rows(self):
        with patch('actions.routing', return_value=({}, {'known': {'absent'}}, set())):
            self.reject('default skin replacements', 'known')
        with patch('actions.routing', return_value=({'enemy': ['known']}, {}, set())):
            self.reject('routing would change', 'known')

    def test_collection_modes_recheck_old_and_skip_only_new_refusals(self):
        keys = {'new #1 ', 'missing'}
        with patch('actions.routing', return_value=({}, {}, keys)):
            self.extend(skins=True)
        self.assertIn('missing: missing effect prefab', self.stdout.getvalue())
        self.assertEqual(set(json.loads(self.index.read_bytes())['effects']), {*self.rows, 'new #1 '})
        self.assertEqual(len(self.inspect.call_args_list), 3)
        self.inspect.reset_mock()
        with patch('actions.referenced', return_value=keys):
            self.extend(data=self.root)
        self.assertEqual(len(self.inspect.call_args_list), 3)

    def test_verify_with_keys_compares_reinspected_old_rows(self):
        self.inspect.side_effect = lambda *_: dict(bundle='effects.ab', scripts=['ParticleEffect'], children=[])
        before = self.sources.read_bytes(), self.index.read_bytes()
        with self.assertRaisesRegex(ValueError, 'existing rows'):
            self.extend('new #1 ', verify=True)
        self.assertEqual(before, (self.sources.read_bytes(), self.index.read_bytes()))

    def test_interruption_before_exchange_leaves_both_files_intact(self):
        before = self.sources.read_bytes(), self.index.read_bytes()
        with patch('actions.ctypes.CDLL') as libc:
            libc.return_value.renameat2.side_effect = KeyboardInterrupt
            with self.assertRaises(KeyboardInterrupt):
                self.extend('new #1 ')
        self.assertEqual(before, (self.sources.read_bytes(), self.index.read_bytes()))

    def test_unrelated_files_are_not_replaced(self):
        note = self.actions / 'note'
        note.write_text('keep')
        self.reject('expected only', 'new #1 ')
        self.assertEqual(note.read_text(), 'keep')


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

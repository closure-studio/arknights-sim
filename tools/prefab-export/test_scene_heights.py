import unittest
from scene_heights import highland


class SceneHeights(unittest.TestCase):
    def test_only_a_uniform_height_and_the_matching_grid_can_be_exported(self):
        low = dict(tileKey='tile_road', heightType=0)
        high = dict(tileKey='tile_wall', heightType=1)
        level = dict(map=[[1, 1], [1, 0]], tiles=[low, high])
        wall = dict(_data=high, _tileKey='tile_wall', _height=0.25, _locateHeightOffset=0)
        road = dict(_data=low, _tileKey='tile_road', _height=0, _locateHeightOffset=0)
        tiles = [wall, road, wall, wall]
        self.assertEqual(highland(level, 2, 2, tiles), '3e800000')
        for reason, changed in [
            ('one highland height', [dict(wall, _height=0.35), *tiles[1:]]),
            ('zero on lowland', [wall, dict(road, _height=0.25), wall, wall]),
            ('zero _locateHeightOffset', [dict(wall, _locateHeightOffset=1), *tiles[1:]]),
            ('tile key', [road, wall, wall, wall]),
            ('height type', [dict(wall, _data=dict(high, heightType=0)), *tiles[1:]]),
            ('dimensions', tiles[:-1]),
        ]:
            with self.subTest(reason=reason), self.assertRaisesRegex(ValueError, reason):
                highland(level, 2, 2, changed)


if __name__ == '__main__':
    unittest.main()

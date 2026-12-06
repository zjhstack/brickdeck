// ★ v4.155 契约守卫：播放源 → 分类注册表（点播/直播分类体系 + 自动建类 + 三态诚实）
import { describe, expect, it, beforeEach } from 'vitest';
import {
  categoriesFor, sourcesForCategory, categoryPlayable, allSources, registerSource,
  __resetRegistryForTest, type SourceDef,
} from './categoryRegistry';

describe('v4.155 分类体系覆盖用户点名的分类', () => {
  beforeEach(() => __resetRegistryForTest());

  it('点播板块含电影/电视剧/动漫/番剧/欧美/韩剧日剧/MV/舞蹈/健身/AI短剧 + 补充分类', () => {
    const ids = categoriesFor('vod').map((c) => c.id);
    for (const id of [
      'movie', 'tv', 'anime', 'bangumi', 'western', 'krjp', 'mv',
      'dance', 'fitness', 'aishort', 'documentary', 'science', 'space', 'artphoto', 'local',
    ]) {
      expect(ids, `缺点播分类 ${id}`).toContain(id);
    }
  });

  it('直播板块按内容主题分类（体育极限/新闻国际/科技科普/音乐现场/主播）', () => {
    const ids = categoriesFor('live').map((c) => c.id);
    for (const id of ['live-sports', 'live-news', 'live-science', 'live-anchor', 'live-music']) {
      expect(ids, `缺直播分类 ${id}`).toContain(id);
    }
  });

  it('福利类不建（不碰擦边内容）', () => {
    expect(categoriesFor('vod').some((c) => c.label.includes('福利'))).toBe(false);
    expect(allSources().some((s) => s.id.includes('fuli'))).toBe(false);
  });
});

describe('v4.155 自动建类：新增源按标签自动创建分类', () => {
  beforeEach(() => __resetRegistryForTest());

  it('registerSource 遇到未知标签会自动建类，初始为空态', () => {
    const before = categoriesFor('vod').map((c) => c.id);
    expect(before).not.toContain('jazz-live');
    const def: SourceDef = {
      id: 'test-jazz', label: '测试爵士', kind: 'custom', scope: 'vod',
      categories: ['jazz-live'], availability: 'empty', loader: 'test', license: 'CC0',
    };
    const created = registerSource(def);
    expect(created.map((c) => c.id)).toContain('jazz-live');
    const cat = categoriesFor('vod').find((c) => c.id === 'jazz-live');
    expect(cat?.availability).toBe('empty');
    expect(sourcesForCategory('jazz-live', 'vod').map((s) => s.id)).toContain('test-jazz');
  });

  it('同 id 重复登记幂等（不产生重复源）', () => {
    const def: SourceDef = {
      id: 'dup-src', label: '重复源', kind: 'custom', scope: 'vod',
      categories: ['dup-cat'], availability: 'ok', loader: 'test', license: 'CC0',
    };
    registerSource(def);
    registerSource(def);
    expect(allSources().filter((s) => s.id === 'dup-src').length).toBe(1);
  });

  it('有 ok 源登记后分类自动从 empty 升为 ok', () => {
    registerSource({
      id: 'ok-jazz', label: '爵士源', kind: 'custom', scope: 'vod',
      categories: ['jazz-upgrade'], availability: 'ok', loader: 'test', license: 'CC0',
    });
    expect(categoryPlayable('jazz-upgrade')).toBe(true);
    expect(categoriesFor('vod').find((c) => c.id === 'jazz-upgrade')?.availability).toBe('ok');
  });
});

describe('v4.155 三态诚实：无合规源分类不伪装可播', () => {
  beforeEach(() => __resetRegistryForTest());

  it('韩剧日剧 / 番剧 / AI短剧 / 主播 标为 none，不可播', () => {
    for (const id of ['krjp', 'bangumi', 'aishort', 'live-anchor']) {
      expect(categoryPlayable(id), `${id} 不应可播`).toBe(false);
      expect(categoriesFor(id.startsWith('live') ? 'live' : 'vod').find((c) => c.id === id)?.availability).toBe('none');
    }
  });

  it('动漫/舞蹈/健身/本机片库/科技直播为 empty（诚实空态）', () => {
    for (const id of ['anime', 'dance', 'fitness', 'local']) {
      expect(categoriesFor('vod').find((c) => c.id === id)?.availability).toBe('empty');
    }
    expect(categoriesFor('live').find((c) => c.id === 'live-science')?.availability).toBe('empty');
  });

  it('电影/纪录片/MV/艺术写真/体育直播/新闻直播可播（有实测源）', () => {
    for (const id of ['movie', 'documentary', 'science', 'mv', 'artphoto', 'live-sports', 'live-news']) {
      expect(categoryPlayable(id), `${id} 应可播`).toBe(true);
    }
  });

  it('none 分类带诚实说明，不含占位/假卡片文案', () => {
    for (const id of ['krjp', 'tv', 'aishort']) {
      const cat = categoriesFor('vod').find((c) => c.id === id);
      expect(cat?.note?.length).toBeGreaterThan(0);
      expect(cat?.note).toMatch(/无合规|版权|暂无/);
    }
  });
});

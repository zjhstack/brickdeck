// ★ v4.155：通用分类筛选条（点播 / 直播共用），分类从 categoryRegistry 派生。
// 三态诚实：ok 可点；empty 可点但显示空态说明；none 不可点（灰显 + title 说明）。
import { memo } from 'react';
import type { Category, SourceScope } from './categoryRegistry';
import { categoriesFor } from './categoryRegistry';

interface Props {
  scope: SourceScope;
  active: string;
  onSelect: (cat: Category) => void;
}

export const CategoryBar = memo(function CategoryBar({ scope, active, onSelect }: Props) {
  const cats = categoriesFor(scope);
  return (
    <div className="catbar" role="tablist" aria-label={scope === 'vod' ? '点播分类' : '直播分类'}>
      {cats.map((c) => {
        const disabled = c.availability === 'none';
        return (
          <button
            key={c.id}
            type="button"
            role="tab"
            aria-selected={active === c.id}
            className={`catbar-item ${active === c.id ? 'on' : ''} ${c.availability}`}
            disabled={disabled}
            title={c.note || c.label}
            onClick={() => !disabled && onSelect(c)}
          >
            <span className="catbar-glyph" aria-hidden="true">{c.glyph}</span>
            <span className="catbar-label">{c.label}</span>
            {c.availability === 'empty' && <span className="catbar-dot" title="暂无内容" />}
            {c.availability === 'none' && <span className="catbar-none" title="无合规源">—</span>}
          </button>
        );
      })}
    </div>
  );
});

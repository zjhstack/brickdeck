-- v3 Phase1 残余：路线计算器
-- 图模型：地点(route_nodes) + 连接(route_edges, 带 cost)，Dijkstra 求最短路径。
-- 纯本地数据，用户维护；不抓取、不访问游戏内存。
CREATE TABLE IF NOT EXISTS route_nodes (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid TEXT UNIQUE NOT NULL,
  game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  note TEXT,
  created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS route_edges (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  uuid TEXT UNIQUE NOT NULL,
  game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
  from_id INTEGER NOT NULL REFERENCES route_nodes(id) ON DELETE CASCADE,
  to_id INTEGER NOT NULL REFERENCES route_nodes(id) ON DELETE CASCADE,
  cost REAL NOT NULL DEFAULT 1,
  note TEXT,
  created_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_route_node_game ON route_nodes(game_id);
CREATE INDEX IF NOT EXISTS idx_route_edge_game ON route_edges(game_id);

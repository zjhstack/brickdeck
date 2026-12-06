-- v4.114.0（G9）：画廊图片的「来源 / 作者」标注
--
-- 为什么要有这两列：网络图只存了一个 URL，过几个月再看根本想不起是从哪存的、
-- 谁画的；下载被跨域挡住、只能浏览器打开原图时，来源字段就是唯一的溯源线索。
-- 两个都可空 —— 绝大多数图不会有作者信息，空就是空，不填假值。

ALTER TABLE gallery_images ADD COLUMN author TEXT;
ALTER TABLE gallery_images ADD COLUMN origin TEXT;

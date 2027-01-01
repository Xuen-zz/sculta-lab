# Treasure chest

按简报做了一只风格化奇幻木箱。单位毫米，Z 向上，锁面朝 -Y。脚本是 `model.sculta`。箱体和弧盖是分开的零件，在箱口对齐，后侧有铰链。

## 做了什么

- 空心箱体，开口朝上，内底一块深色底板。
- 弧形箱盖，内侧掏空，箱口有一圈盖沿。
- 箱身两道铁箍，盖上两道拱形铁带，前后落到箱身。
- 八个转角包角。
- 两侧提环、环座和销钉。
- 正面锁扣：盖上搭扣、箱前锁板、钥匙孔和铜色孔圈。
- 后侧两只铰链。铁件上有铆钉。

预览：Sculta WASM 透明底、工作室图去掉 ISO 标签，再铺到纯白。四视图保留 F / R / T / ISO 标签。导出和预览都不提交。

重建：

```bash
./vendor/sculta/target/release/sculta eval --strict --scene \
  --out models/treasure-chest/exports/scene.glb \
  --render models/treasure-chest/exports/preview.png --view iso --size 1280 \
  models/treasure-chest/model.sculta
./vendor/sculta/target/release/sculta inspect models/treasure-chest/exports/scene.glb
```

## Sculta 做不到、或这次没有做成的

- **木纹 / 真铁**：只有颜色、metallic、roughness 标量。没有贴图、木纹、锈或锤痕。软件预览是工作室着色，不是完整 PBR 视口。
- **游戏可用低模拓扑**：各零件是封闭 CSG 实体。没有重拓扑、LOD、碰撞体、绑定或可开盖动画。盖和箱只是摆在一起。
- **平面着色**：脚本调用了 `flat()`。预览仍是工作室光照下的着色。
- 锁、铰链、提环是可读的几何替身，不是可开合五金。

<img src="crates/app/assets/icon.png" width="128" alt="">

# RocketCraft

[English](README.md) | 日本語

固体ロケットモーターの設計と、ロケットの飛行シミュレーションを一つにしたデスクトップアプリです。
[openMotor](https://github.com/reilleya/openMotor) と [OpenRocket](https://github.com/openrocket/openrocket) の計算をRustで書き直し、直接つないでいます。

![モーター](docs/motor.png)
![ロケット](docs/rocket.png)
![飛行](docs/flight.png)

## 起動

```sh
cargo run --release -p rocketcraft            # GUI
cargo run --release -p rocketcraft-cli -- --help
```

配布用パッケージ(macOSユニバーサル版 `.dmg` とWindows x64版 `.zip`)は、Macで `scripts/package.sh` を実行すると `dist/` にできます。
必要なツールはスクリプトの冒頭に書いてあります。

## 使い方

1. **Motor**: グレインとノズルを編集するか、openMotorの `.ric` を開く。
2. **Use in Rocket**: モーターを機体に搭載する。書き出しは不要。
3. **Flight**: 結果を見る。以後モーターを編集すると、飛行も自動で再計算される。

機体は **Rocket** で編集するか、OpenRocketの `.ork` を開きます。ファイルはドラッグ&ドロップでも開けます。
`.ric` にはケースの寸法と質量が入っていないため、推定値が入ります。**Case で実物の値に直してください。** 飛行結果に影響します。

| キー | 動作 |
|---|---|
| `1` `2` `3` | ワークスペース切り替え |
| `S` | コマンド検索 |
| `Space` | 燃焼・飛行の再生 |
| ドラッグ / 右ドラッグ / スクロール | 回転 / 移動 / 拡大 |

CLIでも同じ連携ができます。

```sh
rocketcraft-cli fly rocket.ork --motor motor.ric --csv flight.csv
```

## 対応ファイル

| 形式 | 読み込み | 書き出し |
|---|---|---|
| `.rcraft`(プロジェクト) | ○ | ○ |
| `.ric`(openMotor) | ○ | ○ |
| `.ork`(OpenRocket) | ○ | × |
| `.eng` | ○ | ○ |
| `.rse` | ○ | × |
| CSV | × | ○ |

## 精度の確認

- **燃焼**: openMotorの回帰テスト用モーター18種と比較し、最大差0.86%。
- **飛行**: OpenRocket付属サンプルのうち、全機能に対応できた41フライトで、保存済みの最高高度との差は平均0.15%、最大0.51%。

上流のリポジトリを取得すれば再現できます。

```sh
OPENMOTOR_DIR=../openMotor OPENROCKET_DIR=../openrocket cargo test --workspace -- --nocapture
```

これは元ソフトとの一致を示すもので、実機の飛行との一致を保証するものではありません。

## 未対応

- ストラップオンブースター、ポッド、チューブフィン: 読み込み時に警告し、その部品を除いて計算する。結果は大きくずれる。
- OpenRocketの拡張機能とスクリプト(空中発射、ロール制御など): 実行せず、画面で知らせる。
- 部品・市販モーターのデータベース、最適化、印刷、多層風。
- フィンと胴体の干渉は細長体理論による近似で、OpenRocketが使うNACA 1307の図表補間とは異なる。超音速では差が出る可能性がある。

## 構成

| クレート | 内容 |
|---|---|
| `crates/motor` | 内部弾道 |
| `crates/flight` | 機体、空力、6自由度飛行、モーターとの連携 |
| `crates/app` | GUI |
| `crates/cli` | コマンドライン |

## 安全

計算結果だけを根拠に、モーターの製作・点火や打ち上げをしないでください。内蔵の推進薬は一般的な値で、実測値ではありません。法令と射場の規則に従ってください。

## ライセンス

(c) 2026 Shohei Aoki。[GPL-3.0](LICENSE)で公開しています(`GPL-3.0-only`)。
openMotorとOpenRocketはどちらもGPL-3.0で、本ソフトはその派生物です。
画面構成は [SolidCraft](https://github.com/tangency-labs/solidcraft) を参考にしました。SolidCraftのコード、名称、ロゴ、アイコンは含まず、提携関係もありません。

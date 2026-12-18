<img src="crates/app/assets/icon.png" width="128" alt="">

# RocketCraft

[English](README.md) | 日本語

**[Webサイト・ダウンロード](https://shohei.github.io/RocketCraft/)**(英語) | **[チュートリアル動画](https://www.youtube.com/watch?v=mKC5-bjYEUs)**(4分、画面の説明は英語)

固体ロケットモーターの設計と、ロケットの飛行シミュレーションを一つにしたデスクトップアプリです。
[openMotor](https://github.com/reilleya/openMotor) と [OpenRocket](https://github.com/openrocket/openrocket) の計算をRustで書き直し、直接つないでいます。

![モーター](docs/motor.png)
![ロケット](docs/rocket.png)
![飛行](docs/flight.png)

## Linuxへのインストール

```sh
# Ubuntu, Debian
sudo curl -fsSLo /usr/share/keyrings/rocketcraft.gpg https://shohei.github.io/RocketCraft/rocketcraft.gpg
echo "deb [signed-by=/usr/share/keyrings/rocketcraft.gpg] https://shohei.github.io/RocketCraft/apt stable main" | sudo tee /etc/apt/sources.list.d/rocketcraft.list
sudo apt update
sudo apt install rocketcraft
# Fedora, RHEL 9
sudo curl -fsSLo /etc/yum.repos.d/rocketcraft.repo https://shohei.github.io/RocketCraft/rocketcraft.repo
sudo dnf install rocketcraft
```

x86_64とarm64で使えます。署名鍵の指紋は `3504 04C5 9ED0 90F5 2D3A A40B 8899 E6CF BC67 2C68` です。コマンド名は `rocketcraft` と `rocketcraft-cli` です。

## 起動

```sh
cargo run --release -p rocketcraft            # GUI
cargo run --release -p rocketcraft-cli -- --help
```

配布用パッケージ(macOSユニバーサル版 `.dmg` とWindows x64版 `.zip`)は、Macで `scripts/package.sh` を実行すると `dist/` にできます。
必要なツールはスクリプトの冒頭に書いてあります。
Linux用パッケージ(`.deb` と `.rpm`、x86_64とarm64)は `scripts/package-linux.sh` で作ります。必要なのはDockerだけです。別のLinuxマシンでビルドするには、そのSSH名を `~/.config/rocketcraft/linux-host` に書きます。
`scripts/package-all.sh` は両方を同時に実行します。
続けて `scripts/package-linux-repo.sh --publish` を実行すると、署名してapt/dnfリポジトリに公開します。`site/` の[Webサイト](https://shohei.github.io/RocketCraft/)も同時に公開します。サイトはGitHubリリースのファイルにリンクするので、先にリリースを作ってください。`~/.config/rocketcraft` の署名鍵が必要です。
`site/` だけを変えたときは、`scripts/package-linux-repo.sh --publish-site` でWebサイトだけを公開できます(Docker不要)。

## 使い方

1. **Motor**: グレインとノズルを編集するか、openMotorの `.ric` を開く。
2. **Use in Rocket**: モーターを機体に搭載し、**Rocket** に移る。書き出しは不要。
3. **Flight**: 結果を見る。以後モーターを編集すると、飛行も自動で再計算される。

機体は **Rocket** で編集するか、OpenRocketの `.ork` を開きます。ファイルはドラッグ&ドロップでも開けます。
`.ric` にはケースの寸法と質量が入っていないため、推定値が入ります。**Case で実物の値に直してください。** 飛行結果に影響します。

### 静的燃焼試験

**Motor > Static Test** で、時間と推力の列があるCSVを開きます。実測の推力曲線が理論曲線に重なり、トータルインパルス、燃焼時間、推力、比推力を並べて比較できます。
読み込むと、このモーターの飛行は実測推力で計算されます。理論推力に戻すには **Fly on** を **Simulated thrust** にします。**Save Measured .eng** で実測データを書き出せます。推進薬質量、ケース、ノズルは設計の値を使います。
単位は見出しから読み取ります(`s`、`ms`、`N`、`kN`、`kgf`、`lbf` など)。見出しがなければ、最初の2列を秒とニュートンとみなします。

### OpenRocket

**Rocket > Save .ork** で機体、モーター、フライトを書き出します。OpenRocket 24.12以前は `.ork` 内の推力曲線を読まないため、モーターの `.eng` もOpenRocketに追加してください。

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
| `.ork`(OpenRocket) | ○ | ○ |
| `.eng` | ○ | ○ |
| `.rse` | ○ | × |
| CSV | 静的燃焼試験の推力 | 燃焼・飛行の結果 |

## 精度の確認

- **燃焼**: openMotorの回帰テスト用モーター18種と比較し、最大差0.86%。
- **飛行**: OpenRocket付属サンプルのうち、全機能に対応できた41フライトで、保存済みの最高高度との差は平均0.16%、最大0.52%。サンプルはOpenRocket 26.11 betaのもの。
- **CP**: フィンと胴体の干渉はOpenRocket 26.11と同じ方式(NACA Report 1307)。OpenRocket 24.12以前はフィンの揚力を小さく見積もるため、CPがより前方に出る。

上流のリポジトリを取得すれば再現できます。

```sh
OPENMOTOR_DIR=../openMotor OPENROCKET_DIR=../openrocket cargo test --workspace -- --nocapture
```

これは元ソフトとの一致を示すもので、実機の飛行との一致を保証するものではありません。

## 未対応

- ストラップオンブースター、ポッド、チューブフィン: 読み込み時に警告し、その部品を除いて計算する。結果は大きくずれる。
- OpenRocketの拡張機能とスクリプト(空中発射、ロール制御など): 実行せず、画面で知らせる。
- 部品・市販モーターのデータベース、最適化、印刷、多層風。

## 更新

新しいリリースが出ると、右上に **Update to x.y.z** が表示されます。クリックして **Update and restart** を押すと、ダウンロード、GitHubが示すSHA-256との照合、アプリの差し替え、再起動まで自動で行います。未保存のプロジェクトがあれば先に確認します。**File > Check for Updates** ですぐに確認することもできます。

- 起動時と、起動中は1日1回、GitHubに最新リリースを問い合わせます。利用者や設計の情報は送りません。更新ウィンドウのチェックボックスで止められます。
- macOSでは、アプリが「アプリケーション」など書き込めるフォルダにある必要があります。`rocketcraft-cli` は、macOSでは更新されません。Windowsではアプリと同じフォルダにあれば更新されます。
- Linuxでは新しい版があることを知らせるだけで、自動では更新しません。`sudo apt update && sudo apt upgrade` または `sudo dnf upgrade` で更新してください。
- 0.1.2以前には更新機能がありません。次の版は一度だけ手動でインストールしてください。

## 構成

| クレート | 内容 |
|---|---|
| `crates/motor` | 内部弾道 |
| `crates/flight` | 機体、空力、6自由度飛行、モーターとの連携 |
| `crates/app` | GUI |
| `crates/cli` | コマンドライン |

## 安全

計算結果だけを根拠に、モーターの製作・点火や打ち上げをしないでください。内蔵の推進薬は一般的な値で、実測値ではありません。法令と射場の規則に従ってください。

## 引用

論文や報告書でRocketCraftを使った場合は、使用したバージョンを入れて引用してください。

> Aoki, S. (2026). *RocketCraft* (Version x.y.z) [Computer software]. Zenodo. https://doi.org/10.5281/zenodo.25336398

このDOIは全バージョン共通です。0.1.8以降は、バージョンごとのDOIも [Zenodo](https://doi.org/10.5281/zenodo.25336398) にあります。
GitHubのページの **Cite this repository** から、最新版の引用をAPAやBibTeXの形式でコピーできます([CITATION.cff](CITATION.cff))。
計算の元になった [openMotor](https://github.com/reilleya/openMotor) と [OpenRocket](https://github.com/openrocket/openrocket) も、併せて引用してください。

## ライセンス

(c) 2026 Shohei Aoki。[GPL-3.0](LICENSE)で公開しています(`GPL-3.0-only`)。
openMotorとOpenRocketはどちらもGPL-3.0で、本ソフトはその派生物です。
画面構成は [SolidCraft](https://github.com/tangency-labs/solidcraft) を参考にしました。SolidCraftのコード、名称、ロゴ、アイコンは含まず、提携関係もありません。

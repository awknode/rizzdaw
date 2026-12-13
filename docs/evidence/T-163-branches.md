# Remote review against 3c6704b0470706b4435d7e42dd08d49eca28e4cf

Reproduce with `git merge-base --is-ancestor TIP MAIN` (exit 0) or
`git cherry MAIN TIP` (all minus: patch equivalents; inspect before pruning).
Integration refs are retained even when merged. Other branches are unclassified.

| Remote | Tip | Evidence |
|---|---|---|
| `origin/feature/studio` | `0f7c7f5491865c3f66f3e0c5a8cdad1628c0a22e` | 1 patch-equivalent commits; review only |
| `origin/integration/windows-clip-view` | `2f5f22e7df5e8d6b664c61ee914ed814fea9c1d0` | ancestor of main |
| `origin/integration/windows-link` | `c7e1712c1ed6b7a90504cbab04b389e81309e879` | ancestor of main |
| `origin/integration/windows-signal` | `5b7bd7a567234ce6f544f761179ee86dccfd5f28` | ancestor of main |
| `origin/preview/clip-view` | `da45e901c422f57295dd4a875d902f9d88ce932b` | ancestor of main |
| `origin/preview/compose` | `62e209144430224da7d183a254a91c1aea86757b` | ancestor of main |
| `origin/preview/create` | `1b81eae449adad85b4945dbcebaed41499be11fa` | ancestor of main |
| `origin/preview/link` | `ad3d50952920bf43d9cf83cb679e5102daaeda80` | ancestor of main |
| `origin/preview/live` | `8f7350b84e4aa87e00f77dffe3fa24135b4878be` | ancestor of main |
| `origin/preview/mix` | `f0c33b62770e5d282f54ccb9747f1f1266be98df` | ancestor of main |
| `origin/preview/performance` | `19c3a004c3a5e8252267de7d2b8805a873f93e5f` | ancestor of main |
| `origin/preview/pulse` | `7bb6f7e87d0e561336b90c8ef1efab15e32e8732` | ancestor of main |
| `origin/preview/sessions` | `0b31b4bd52fad925753de7e5e11e1e7833f02b5a` | ancestor of main |
| `origin/preview/signal` | `6cbc6ff5c97500f59ee813f529e1e90731a8ee24` | ancestor of main |
| `origin/preview/studio` | `4482953a177596303c42e976f71024021bdf0473` | ancestor of main |
| `origin/preview/takes` | `3dac88d3e69032d5fa525b8c49dc5c5647aab62d` | ancestor of main |
| `origin/preview/website` | `95c34207b6783a44584a326039b842f15a50fef9` | ancestor of main |
| `origin/preview/workspace` | `60f3aeaab33821c056f7a17eacf831b19da69858` | ancestor of main |
| `origin/site/release-0.1.0` | `d418239292709812a0613fdc1d9def5774b6fe5d` | ancestor of main |
| `origin/task/L-PRE` | `b76df345e19221ef555a14663c5820edac676b2c` | 3 patch-equivalent commits; review only |
| `origin/task/T-100` | `f60ba778131304ee0958e64073da9ed917a058d9` | 3 patch-equivalent commits; review only |
| `origin/task/T-101` | `88773ae576d021924050a84854b4108fef1a931a` | 2 patch-equivalent commits; review only |
| `origin/task/T-102` | `99f80761d5ca29c769f78259d70f00705152f7d3` | 1 patch-equivalent commits; review only |
| `origin/task/T-103` | `214841edd0f5d7fddbff85f3ec3c66e2b739bdcd` | 2 patch-equivalent commits; review only |
| `origin/task/T-104` | `2a5d2ac451a0f759b21e37da84864c8fa2122771` | 5 patch-equivalent commits; review only |
| `origin/task/T-105` | `be0c8fc8181b9ddfed0eed17a7ab12d8af34e139` | 1 patch-equivalent commits; review only |
| `origin/task/T-22` | `046dbaa2b1be30b4ede60fc57de866ac9314b947` | 11 patch-equivalent commits; review only |
| `origin/task/T-30` | `a7d7d3be2afec20097d3d48ed09db3062940fe97` | 12 patch-equivalent commits; review only |
| `origin/task/T-31` | `4292d4073338c2df804af38c080e5c92d7592d08` | 8 patch-equivalent commits; review only |
| `origin/task/T-34` | `913019f3076644f966987f75804a3b7b8fa172ee` | ancestor of main |
| `origin/task/T-44` | `67340326ed15044114c0fc6c1a4593a6bfa1a637` | 6 patch-equivalent commits; review only |
| `origin/task/T-45` | `66e64c5a69330f19704740c970b13fc850d57947` | 4 patch-equivalent commits; review only |
| `origin/task/T-46` | `8db2567c97f5443a4b4dc9a3049175cfff0487df` | 6 patch-equivalent commits; review only |
| `origin/task/T-47` | `7ac726d871e9f30211798ca52291689615349a20` | 6 patch-equivalent commits; review only |
| `origin/task/T-48` | `a69cdc35b2569509afff916c6fbc7491089e50fb` | 8 patch-equivalent commits; review only |
| `origin/task/T-49` | `b863f59ac959ef38189b660ec952308f64497b0e` | 4 patch-equivalent commits; review only |
| `origin/task/T-50` | `7cd800b9053164c8316608b0eadc6cb6691d3687` | 1 patch-equivalent commits; review only |
| `origin/task/T-51` | `ce3f0e19609639ffe796ba7142c483d511e9357a` | 1 patch-equivalent commits; review only |
| `origin/task/T-52` | `82e5fedd518cc5b590d183c1398cbc2403931e4f` | 1 patch-equivalent commits; review only |
| `origin/task/T-53` | `098481cc08068dfbbc3377d310d984ccf3638d33` | 3 patch-equivalent commits; review only |
| `origin/task/T-54` | `4919b37d7e431c9e60d8dd0fb85baaec8633e012` | 4 patch-equivalent commits; review only |
| `origin/task/T-55` | `c9dfe3ebf56424d5868e7badc18afa3f51efaf74` | 3 patch-equivalent commits; review only |
| `origin/task/T-56` | `64a8a6459fdf31b21bc603a7599c8377015410b0` | 5 patch-equivalent commits; review only |
| `origin/task/T-57` | `79ba820afbe4e2ef74ff53d3e02f2e7ac99714ba` | 4 patch-equivalent commits; review only |
| `origin/task/T-58` | `61e548e54dfc14502e0c64835a554701f3e49685` | 3 patch-equivalent commits; review only |
| `origin/task/T-59` | `4a826ab3a7796270030afe3cf542fc7c0cd1f5cf` | 3 patch-equivalent commits; review only |
| `origin/task/T-60` | `bb2e764ce4cc1c7a78b8101030a21bbde21525e6` | 1 patch-equivalent commits; review only |
| `origin/task/T-61` | `42996fe4c91d321a2b2d724ce21ff5d3cc7a2773` | 1 patch-equivalent commits; review only |
| `origin/task/T-62` | `2dea14c423faa6c098ec0e0a1e6f1977a6fcb54f` | 1 patch-equivalent commits; review only |
| `origin/task/T-63` | `425431a97368d27c9d8dba7ed2458ee2564146c8` | 1 patch-equivalent commits; review only |
| `origin/task/T-64` | `a62350a7d63183d482a9098705d4ffd698cb65a6` | 6 patch-equivalent commits; review only |
| `origin/task/T-65` | `76312a1810960586f11d868fc8f6b1a10dddbec4` | 3 patch-equivalent commits; review only |
| `origin/task/T-66` | `90623d2ed306a04f42209b75d93dca826e9092fe` | 4 patch-equivalent commits; review only |
| `origin/task/T-67` | `1c3def275175c61ecf2d26bda1cf3906adb357dc` | 4 patch-equivalent commits; review only |
| `origin/task/T-68` | `787b9cdeed04d45a4fe8cf9dab134067676aa368` | 1 patch-equivalent commits; review only |
| `origin/task/T-69` | `a2503a5735b2c4f0970aa53b82d46a08cb5e78e5` | 1 patch-equivalent commits; review only |
| `origin/task/T-70` | `a0d69d1633e838994fa3a82b2c6e3be48010f95c` | 1 patch-equivalent commits; review only |
| `origin/task/T-72` | `c15f94998b147d6c8ebd6d9fb7594494bbacd8ef` | 2 patch-equivalent commits; review only |
| `origin/task/T-73` | `1f644fd5121434a5bccfa19ec481deaccc47b64f` | 1 patch-equivalent commits; review only |
| `origin/task/T-74` | `87d334ea845ecde461033eff29bb265d95cfb8fe` | 6 patch-equivalent commits; review only |
| `origin/task/T-75` | `07e8712f1939db4cdf0d70887efd5822f70954f4` | 5 patch-equivalent commits; review only |
| `origin/task/T-76` | `f8ff91e3035f125a33d9ea0e202c271555c87985` | 3 patch-equivalent commits; review only |
| `origin/task/T-77` | `96530c09499f0a32741970c476deb105a812fb19` | 2 patch-equivalent commits; review only |
| `origin/task/T-78` | `240ae67c3255ea27cb0cc640a1dd7de25839947a` | 3 patch-equivalent commits; review only |
| `origin/task/T-79` | `4672027b3bcb113c7c210f3fc6f82787d0590b0e` | 1 patch-equivalent commits; review only |
| `origin/task/T-80` | `4041c206dcfcc8b7ff687c773a404c883b4daddf` | 1 patch-equivalent commits; review only |
| `origin/task/T-81` | `69132d216cb56461e16ce219bedeff67fd5773c5` | 3 patch-equivalent commits; review only |
| `origin/task/T-82` | `1a1735c7a9c428f8e682d94e27e86bb023e5730b` | 2 patch-equivalent commits; review only |
| `origin/task/T-83` | `32cfd12b87369798a3b75975bf5e98b6f2afa45e` | 3 patch-equivalent commits; review only |
| `origin/task/T-84` | `3b19f8c52ef959225e7378b19918ed1b24381644` | 2 patch-equivalent commits; review only |
| `origin/task/T-85` | `e8e5b5a5ca4d38c76ccc3a776c83779709e567a9` | 3 patch-equivalent commits; review only |
| `origin/task/T-86` | `caa81ff899ae6a2eb6ff1beca2a5c514fb617d12` | 3 patch-equivalent commits; review only |
| `origin/task/T-87` | `21b59b442ec11f3d1c19c181e6e91934f5c92048` | 2 patch-equivalent commits; review only |
| `origin/task/T-88` | `bee1be356ca7afd26a59b9189fed2a61f10e51c9` | 3 patch-equivalent commits; review only |
| `origin/task/T-89` | `3ef624bbbd031580478cde380c04da1cbdcba35b` | 3 patch-equivalent commits; review only |
| `origin/task/T-90` | `12d30ffb4f8222987fd2e325b144f08faa209f0a` | 2 patch-equivalent commits; review only |
| `origin/task/T-91` | `cd5e8223a9159cfbcc8cbe08e5cb7c623ad18381` | 2 patch-equivalent commits; review only |
| `origin/task/T-92` | `5144a98c748595f35c0e77017b5ae8d3ba6b0c7e` | 2 patch-equivalent commits; review only |
| `origin/task/T-93` | `1a702c610296163dccd8a76e3c363b398aab1a3d` | 1 patch-equivalent commits; review only |
| `origin/task/T-94` | `532fcafb94ec31d47fd6d85e0f68aeefd840f2fe` | 1 patch-equivalent commits; review only |
| `origin/task/T-95` | `daba8b608f29d746ebb777cbe7066896b1387c80` | 2 patch-equivalent commits; review only |
| `origin/task/T-96` | `9226c6184dd59e732d8dcac6b5485b76d1dc43e9` | 5 patch-equivalent commits; review only |
| `origin/task/T-97` | `0873fd7c25e514a6d446336821e001dcdc2e1279` | 5 patch-equivalent commits; review only |
| `origin/task/T-98` | `7e74812943b3c40666f8a4ef2b60e25013b2c9d4` | 4 patch-equivalent commits; review only |
| `origin/task/T-99` | `455a7b69d7ddf9dda7369417639eb9a35b3b1bf9` | 3 patch-equivalent commits; review only |

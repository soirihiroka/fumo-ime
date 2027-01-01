// Official Moonshine Voice ORT assets. Pinned sizes and SHA-256; MIT.
// Catalog source: moonshine-ai/moonshine d8d8fa29d05ca67441a7719e70099f9f48917a93.
use super::{ModelFile, ModelId};
pub(crate) fn files(id: ModelId) -> &'static [ModelFile] {
    match id {
        ModelId::EnglishTiny => &[
            ModelFile {
                name: "adapter.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/adapter.ort",
                size: 1319616,
                sha256: "c5f9f7cc98c27a965d8e200816f7e5c07b892712bb30cf07444bbde4ffd38199",
            },
            ModelFile {
                name: "cross_kv.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/cross_kv.ort",
                size: 1287504,
                sha256: "5f68900da4ea20f40fbe67bbec36399f0d47faedbd7198b29abd9dc5f472ef9f",
            },
            ModelFile {
                name: "decoder_kv.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/decoder_kv.ort",
                size: 32748720,
                sha256: "6564f2c9a19de44195a53e336e07d05108f14babab57105d623bb68b79572d75",
            },
            ModelFile {
                name: "encoder.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/encoder.ort",
                size: 7675392,
                sha256: "617e403b2aae48f2474e0b148bf835deb9510bc8692efeabfe27203959a3256e",
            },
            ModelFile {
                name: "frontend.model.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/frontend.model.ort",
                size: 23392,
                sha256: "5662679f0e5758646d8eade3bc4b5d9ebda875feb6e696c0cc5f1a08fea2219e",
            },
            ModelFile {
                name: "frontend.weights.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/frontend.weights.ort",
                size: 2093416,
                sha256: "55c91d7efab9f7506d7d753131cba72145ff016be3447319fe414a31e13f25b4",
            },
            ModelFile {
                name: "streaming_config.json",
                remote: "https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/streaming_config.json",
                size: 509,
                sha256: "74fe5ddebd63b17caf59e8a3b18c17547ff7bce1642050edbb1c3962674f8950",
            },
            ModelFile {
                name: "tokenizer.bin",
                remote: "https://download.moonshine.ai/model/tiny-streaming-en/quantized_26_11_02/tokenizer.bin",
                size: 249974,
                sha256: "6884b35fd6377d4c4d32336a0bc152f36b64d1e45b6503683cdc238250a8472d",
            },
        ],
        ModelId::EnglishSmall => &[
            ModelFile {
                name: "adapter.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-en/quantized_26_11_02/adapter.ort",
                size: 2870320,
                sha256: "100d4806a3ba19b739fa9ae5c952e4d5267983090eea4a085e08d3e0bfd6875b",
            },
            ModelFile {
                name: "cross_kv.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-en/quantized_26_11_02/cross_kv.ort",
                size: 5356496,
                sha256: "aa0ed033b7065ef744c36dce00228c708b43f2f2410e8ec782a960105c8595f7",
            },
            ModelFile {
                name: "decoder_kv.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-en/quantized_26_11_02/decoder_kv.ort",
                size: 82043616,
                sha256: "e4fae3869851b861177b5e1619c77ec9262365b2747ec322298d11753e88b38d",
            },
            ModelFile {
                name: "encoder.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-en/quantized_26_11_02/encoder.ort",
                size: 44148536,
                sha256: "f61486dc7b017cee99196366dcc977a173f45f2f387b0b7977695d0f0565d234",
            },
            ModelFile {
                name: "frontend.model.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-en/quantized_26_11_02/frontend.model.ort",
                size: 26992,
                sha256: "4a8d5ef7e99a5e3011dbf09ffac4176056587f2aec20f885d606b9f55fbed408",
            },
            ModelFile {
                name: "frontend.weights.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-en/quantized_26_11_02/frontend.weights.ort",
                size: 7769416,
                sha256: "5379f3dfebe849c6cbacf84f0aa7441956f9572efe1720d44aa267e7dff93056",
            },
            ModelFile {
                name: "streaming_config.json",
                remote: "https://download.moonshine.ai/model/small-streaming-en/quantized_26_11_02/streaming_config.json",
                size: 512,
                sha256: "26f02b6afb22d60871a5efd85c3d38e569cc0ddb6c5eb6e93d3260152ae8a47a",
            },
            ModelFile {
                name: "tokenizer.bin",
                remote: "https://download.moonshine.ai/model/small-streaming-en/quantized_26_11_02/tokenizer.bin",
                size: 249974,
                sha256: "6884b35fd6377d4c4d32336a0bc152f36b64d1e45b6503683cdc238250a8472d",
            },
        ],
        ModelId::EnglishMedium => &[
            ModelFile {
                name: "adapter.ort",
                remote: "https://download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02/adapter.ort",
                size: 3651256,
                sha256: "cbc25da09b781d3c7e4519fe7e7869d47caa6659e73b7d6f3dcc00613a5947af",
            },
            ModelFile {
                name: "cross_kv.ort",
                remote: "https://download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02/cross_kv.ort",
                size: 11643720,
                sha256: "5a93856515ee2ba577ab968f1238a55b84e6d4cc55b005f7d82d618d7b2db0fc",
            },
            ModelFile {
                name: "decoder_kv.ort",
                remote: "https://download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02/decoder_kv.ort",
                size: 147137432,
                sha256: "83916c35fe11999ab1034cbc840602268b4f054282d4d7e0376ff2e55dcd4810",
            },
            ModelFile {
                name: "encoder.ort",
                remote: "https://download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02/encoder.ort",
                size: 94705336,
                sha256: "29ceb7c83876b44a2c47200f5f864c602e4a91d80fd8a09b17246b5b64f2341d",
            },
            ModelFile {
                name: "frontend.model.ort",
                remote: "https://download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02/frontend.model.ort",
                size: 28768,
                sha256: "70d3b8de94e3b8e3b81b0fbb019e32a67d3eb40a174292e0db2e3536bdd833ba",
            },
            ModelFile {
                name: "frontend.weights.ort",
                remote: "https://download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02/frontend.weights.ort",
                size: 11889512,
                sha256: "627934b415c8db6f275a14e59ff419436b27279e00bbc8ea30a274973dfc6dec",
            },
            ModelFile {
                name: "streaming_config.json",
                remote: "https://download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02/streaming_config.json",
                size: 513,
                sha256: "28e83b7a28e91472692a035e0dae3116422ae43aeb2bef5ed822c44ce89b88af",
            },
            ModelFile {
                name: "tokenizer.bin",
                remote: "https://download.moonshine.ai/model/medium-streaming-en/quantized_26_11_02/tokenizer.bin",
                size: 249974,
                sha256: "6884b35fd6377d4c4d32336a0bc152f36b64d1e45b6503683cdc238250a8472d",
            },
        ],
        ModelId::JapaneseTiny => &[
            ModelFile {
                name: "adapter.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-ja/quantized_26_08_23/adapter.ort",
                size: 1318472,
                sha256: "25f302e6203028e487d1b1f93db6fe5baf587373498062190160de70e0c4ae58",
            },
            ModelFile {
                name: "cross_kv.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-ja/quantized_26_08_23/cross_kv.ort",
                size: 1288120,
                sha256: "170ee70aeb3c82fd067193add0d1a8619cd16d4de80a5e0239dac12d956e8575",
            },
            ModelFile {
                name: "decoder_kv.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-ja/quantized_26_08_23/decoder_kv.ort",
                size: 19717336,
                sha256: "ccc047610727f9fe039212a0b2370a7f970e80776376a229181a76998ff5af20",
            },
            ModelFile {
                name: "encoder.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-ja/quantized_26_08_23/encoder.ort",
                size: 7772792,
                sha256: "6420c180be55732d10db7a85f8966237bbbeee3b47addab4790ed81c22dde2cf",
            },
            ModelFile {
                name: "frontend.model.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-ja/quantized_26_08_23/frontend.model.ort",
                size: 27608,
                sha256: "c6fdee4c81d421617b9571e43cf952dc1e7e4f45d0cb1dbf13104ee8af4ffd45",
            },
            ModelFile {
                name: "frontend.weights.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-ja/quantized_26_08_23/frontend.weights.ort",
                size: 2093288,
                sha256: "673a7177f030da9ce948daa1af44ec5425b6f0825348aacb80f6a01c18e42a07",
            },
            ModelFile {
                name: "streaming_config.json",
                remote: "https://download.moonshine.ai/model/tiny-streaming-ja/quantized_26_08_23/streaming_config.json",
                size: 509,
                sha256: "d31afd7c2dd5ee9ae3fa232312c5b42cb3e4fe1c6e9c53d885f2bea63023790a",
            },
            ModelFile {
                name: "tokenizer.bin",
                remote: "https://download.moonshine.ai/model/tiny-streaming-ja/quantized_26_08_23/tokenizer.bin",
                size: 101836,
                sha256: "9f2599f20c3a9b03d79dbe122e443647c6589ce8e5c73e65e5c5d6f73485d5de",
            },
        ],
        ModelId::JapaneseSmall => &[
            ModelFile {
                name: "adapter.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-ja/quantized_26_08_23/adapter.ort",
                size: 2869296,
                sha256: "edcf20b9d0bc0a92bc0ddf37d8b96599de35a6cbee970368ed74c774b055e546",
            },
            ModelFile {
                name: "cross_kv.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-ja/quantized_26_08_23/cross_kv.ort",
                size: 5358752,
                sha256: "fbd18ec7b9514391d7121f4d4abec1be05a60e94a0f174061428380bf772c3e7",
            },
            ModelFile {
                name: "decoder_kv.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-ja/quantized_26_08_23/decoder_kv.ort",
                size: 61314512,
                sha256: "1246d81eeb96df05d0163dcd48ce271a061b01aa3aea047239fbde22485248be",
            },
            ModelFile {
                name: "encoder.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-ja/quantized_26_08_23/encoder.ort",
                size: 44358376,
                sha256: "1da7cc82cb91d30ad9dc4e338fb80e7a2336b2c8ad634b826419222698fbe3a5",
            },
            ModelFile {
                name: "frontend.model.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-ja/quantized_26_08_23/frontend.model.ort",
                size: 31208,
                sha256: "de65092295f011a39ee569f03d073e3564d94252efd74ebde16d720bcc43e38b",
            },
            ModelFile {
                name: "frontend.weights.ort",
                remote: "https://download.moonshine.ai/model/small-streaming-ja/quantized_26_08_23/frontend.weights.ort",
                size: 7769288,
                sha256: "4e89578a495a6c4dd5632e7acaf2fc38841e6831738c2702ef10f873125a14ec",
            },
            ModelFile {
                name: "streaming_config.json",
                remote: "https://download.moonshine.ai/model/small-streaming-ja/quantized_26_08_23/streaming_config.json",
                size: 512,
                sha256: "12d16c7f5ea6734d197b79baf47914ea7e996d6fca8d303a19aca10d0617cecc",
            },
            ModelFile {
                name: "tokenizer.bin",
                remote: "https://download.moonshine.ai/model/small-streaming-ja/quantized_26_08_23/tokenizer.bin",
                size: 101836,
                sha256: "9f2599f20c3a9b03d79dbe122e443647c6589ce8e5c73e65e5c5d6f73485d5de",
            },
        ],
        ModelId::ChineseTiny => &[
            ModelFile {
                name: "adapter.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-zh/quantized_26_08_24/adapter.ort",
                size: 1318472,
                sha256: "84d1bed88310f5b6dd452203bcaffb765f017a7d06da8d84a898235ef5c90e12",
            },
            ModelFile {
                name: "cross_kv.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-zh/quantized_26_08_24/cross_kv.ort",
                size: 1288120,
                sha256: "22c2261f3120b766a91deceb4f32ca0bef0a8f2b181509ad0dc9fe6adbd0c23a",
            },
            ModelFile {
                name: "decoder_kv.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-zh/quantized_26_08_24/decoder_kv.ort",
                size: 19717336,
                sha256: "5caf9e4e9eaa39b93122338bfbad2917630afc51293f6229b935ae7df28bed33",
            },
            ModelFile {
                name: "encoder.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-zh/quantized_26_08_24/encoder.ort",
                size: 7772792,
                sha256: "4270ca0e1ecd10e78d658b08b91d81c7f913511177e1ad461c8a9d9d0903503d",
            },
            ModelFile {
                name: "frontend.model.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-zh/quantized_26_08_24/frontend.model.ort",
                size: 27608,
                sha256: "d27a9c994b43fa6568121f502e8b99d511ffd0425d4090ffddcc82c9a5667971",
            },
            ModelFile {
                name: "frontend.weights.ort",
                remote: "https://download.moonshine.ai/model/tiny-streaming-zh/quantized_26_08_24/frontend.weights.ort",
                size: 2090728,
                sha256: "ac56e8ee7780e1f254ee26f2d9c9a3b3c6cfd2f6822cb3944924ae321f86dc50",
            },
            ModelFile {
                name: "streaming_config.json",
                remote: "https://download.moonshine.ai/model/tiny-streaming-zh/quantized_26_08_24/streaming_config.json",
                size: 509,
                sha256: "d31afd7c2dd5ee9ae3fa232312c5b42cb3e4fe1c6e9c53d885f2bea63023790a",
            },
            ModelFile {
                name: "tokenizer.bin",
                remote: "https://download.moonshine.ai/model/tiny-streaming-zh/quantized_26_08_24/tokenizer.bin",
                size: 74587,
                sha256: "f172da002a818b9968d5c7a995cc7c51acf2168331ab5f914b5b0860ceab8236",
            },
        ],
    }
}

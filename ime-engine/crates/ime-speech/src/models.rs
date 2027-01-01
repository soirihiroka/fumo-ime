use crate::ModelId;
mod onnx;
pub(crate) use onnx::files as onnx_files;

pub(crate) fn all_files(id: ModelId) -> Vec<&'static ModelFile> {
    source(id).files.iter().chain(onnx_files(id)).collect()
}

pub(crate) struct ModelFile {
    pub name: &'static str,
    pub remote: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub(crate) struct ModelSource {
    pub repository: &'static str,
    pub revision: &'static str,
    pub files: &'static [ModelFile],
}

// Official Moonshine streaming checkpoints pinned by revision and SHA-256.
pub(crate) fn source(id: ModelId) -> ModelSource {
    match id {
        ModelId::EnglishTiny => ModelSource {
            repository: "moonshine-ai/moonshine-streaming-tiny",
            revision: "f8e9dfd8c562c257c151a907b7b7f2fe8ff8511a",
            files: &[
                ModelFile {
                    name: "config.json",
                    remote: "config.json",
                    size: 1421,
                    sha256: "166861753adaf928ae99b3709bfb1da47cb76319be58f37c6f9b7a539ce371f0",
                },
                ModelFile {
                    name: "tokenizer.json",
                    remote: "tokenizer.json",
                    size: 1676069,
                    sha256: "28bbc54a47dfa33673affa26010f23ac452685b18c76e81451d9b3ea25a54d54",
                },
                ModelFile {
                    name: "model.safetensors",
                    remote: "model.safetensors",
                    size: 176237308,
                    sha256: "0ab3443dabd95a4afb35f0a26155428c03b7c3c450fa6923ffdac4510ba3d040",
                },
            ],
        },
        ModelId::EnglishSmall => ModelSource {
            repository: "moonshine-ai/moonshine-streaming-small",
            revision: "2c036506f23a09c18df5a50057599ba6d9280999",
            files: &[
                ModelFile {
                    name: "config.json",
                    remote: "config.json",
                    size: 1579,
                    sha256: "9196efd60b559dc4dc4e9fab08a7b0fce3501d0373b995158c6c6d3ab9b58461",
                },
                ModelFile {
                    name: "tokenizer.json",
                    remote: "tokenizer.json",
                    size: 1676069,
                    sha256: "28bbc54a47dfa33673affa26010f23ac452685b18c76e81451d9b3ea25a54d54",
                },
                ModelFile {
                    name: "model.safetensors",
                    remote: "model.safetensors",
                    size: 560571228,
                    sha256: "003635df57b9a47771fd94a6290ab517d7487d0026c165ca9f2ac90411802646",
                },
            ],
        },
        ModelId::EnglishMedium => ModelSource {
            repository: "moonshine-ai/moonshine-streaming-medium",
            revision: "57b843633a8c183cadf6699ffa761377a933a866",
            files: &[
                ModelFile {
                    name: "config.json",
                    remote: "config.json",
                    size: 1739,
                    sha256: "a7dced612603dc81ee2604242ccc69cb81131077b92a9a32eef8d6976b5d0efa",
                },
                ModelFile {
                    name: "tokenizer.json",
                    remote: "tokenizer.json",
                    size: 1676069,
                    sha256: "28bbc54a47dfa33673affa26010f23ac452685b18c76e81451d9b3ea25a54d54",
                },
                ModelFile {
                    name: "model.safetensors",
                    remote: "model.safetensors",
                    size: 1063634564,
                    sha256: "1b431906c919f373c671ffe8516a0125a4e3ffca4a69255c7fd05782abf6a103",
                },
            ],
        },
        ModelId::JapaneseTiny => ModelSource {
            repository: "moonshine-ai/moonshine-streaming-tiny-ja",
            revision: "a82871d17fede2efad4540d4a32eabb515fea5fa",
            files: &[
                ModelFile {
                    name: "config.json",
                    remote: "config.json",
                    size: 1495,
                    sha256: "6c49ec398e57e1c3146c77772089287746fe3f6209ad2579c70bc8e8eb304424",
                },
                ModelFile {
                    name: "tokenizer.json",
                    remote: "tokenizer.json",
                    size: 430516,
                    sha256: "835d8cdfb45dfe27a1fe2910f98a1d49ae0c42180b26fb375eb1743ec03ddbfe",
                },
                ModelFile {
                    name: "model.safetensors",
                    remote: "model.safetensors",
                    size: 108079716,
                    sha256: "3bc56e21916d2766f3915a30feefd5c5a2e8311ddffc6f0c9eafcb1ca17ba53d",
                },
            ],
        },
        ModelId::JapaneseSmall => ModelSource {
            repository: "moonshine-ai/moonshine-streaming-small-ja",
            revision: "ac31061435fad5e523f84666035ba033efef4b41",
            files: &[
                ModelFile {
                    name: "config.json",
                    remote: "config.json",
                    size: 1653,
                    sha256: "bfd932c804df9cde662468a8f933763cd5174bfed2c043b2440b4daaa702efbd",
                },
                ModelFile {
                    name: "tokenizer.json",
                    remote: "tokenizer.json",
                    size: 430516,
                    sha256: "835d8cdfb45dfe27a1fe2910f98a1d49ae0c42180b26fb375eb1743ec03ddbfe",
                },
                ModelFile {
                    name: "model.safetensors",
                    remote: "model.safetensors",
                    size: 451519204,
                    sha256: "00632710408203297ff91eb8b9b09bbc8b9869ab812872839229622fbb67b96a",
                },
            ],
        },
        ModelId::ChineseTiny => ModelSource {
            repository: "moonshine-ai/moonshine-streaming-tiny-zh",
            revision: "32952a39f7c5159069993b2412431fe6fc8a89e7",
            files: &[
                ModelFile {
                    name: "config.json",
                    remote: "config.json",
                    size: 1495,
                    sha256: "6c49ec398e57e1c3146c77772089287746fe3f6209ad2579c70bc8e8eb304424",
                },
                ModelFile {
                    name: "tokenizer.json",
                    remote: "tokenizer.json",
                    size: 319423,
                    sha256: "fb3bdc02318e53ad6120c8db7d036527a74231e2ee768fd3b8cb1964cb061bb7",
                },
                ModelFile {
                    name: "model.safetensors",
                    remote: "model.safetensors",
                    size: 108079716,
                    sha256: "4c1a9b8de573964fba558101b3212c7eebd8b2646a644c09e2f340522b850baa",
                },
            ],
        },
    }
}

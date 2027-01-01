load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_python//python:defs.bzl", "py_binary", "py_test")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

_SOLOIST_X86_64_BINS = {
    "soloist_v2.1.1_30f9bd47": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_30f9bd47",
        "sha256": "e9821187c1821102c5d6ba94b15d1df11b0ca6645d79e36aed674f103ee52061",
        "sha512": "731ea0fc66b8b0ecb9bb4d6e81e10307a4eca0b86d3a13a60446a258bf40c65f48054990ab0fb4f7103b7c85ec6cc3583a7514da7fb38cf2957c26a8eba462c3",
        "md5": "afd7214a479fe8818cff706f47e366ce",
        "justification": "Spotify Soloist playback daemon (v2.1.1_30f9bd47)",
    },
    "soloist_v2.1.1_234ddf46": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_234ddf46",
        "sha256": "f7af2cfd6ae2dbef04d235a4c29700e58304d7e856cfd7c1c394cd4784686abe",
        "sha512": "cf8886301671fa408c8046a4413a2a0838048beee023de7cdc82c9916a1d4a5b0b83303a3883d00df5921cb17eff46984fc12503eda06fb0724a7aff615665ad",
        "md5": "7c00422a70c8301c863df092ab56415b",
        "justification": "Spotify Soloist playback daemon (v2.1.1_234ddf46)",
    },
    "soloist_v2.1.1_6050c69c": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_6050c69c",
        "sha256": "7c521da6ee0829810f54bf6f80373a268ae58351638fd90e798067ea26d43ccb",
        "sha512": "22172cbca9e06f83ca3789e83fafb93681dbd18de4f2736f7d074b14514aaf46bd622acaa464eb252b89e644dec9c3d559338b085f722759395b1d4b0aa3b444",
        "md5": "bfbe2b287b6c2f5a2484f61206a909f9",
        "justification": "Spotify Soloist playback daemon (v2.1.1_6050c69c)",
    },
    "soloist_v2.1.1_dc7c4593": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_dc7c4593",
        "sha256": "510f64f3b11985b22ecff7ce709b79fea84bbe852cf7f9b43134dd89e0dd8d10",
        "sha512": "d92633a5104878d7ce3e9754754bff39b9f68f0c6b6ad84a1390f8816432f2b581b0a013b4132254c58aa07fea467c2e5769d0fa9d9b70f476677162b7874ed4",
        "md5": "8632ad44b58f69b2260712fd90818940",
        "justification": "Spotify Soloist playback daemon (v2.1.1_dc7c4593)",
    },
    "soloist_v2.1.1_eb1e9e7f": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_eb1e9e7f",
        "sha256": "cc6035e0aebc1b97e2f9517c43ce62c85174c1bc97ba39b552f0f5c059dc718b",
        "sha512": "cdf52cef0d1c1bda642b85a60c65dc045e598910dac076a0363d462c47cc0caf8b43d5353e8420573884a625f837a2ea08a0771f8d084ec05246028f9bbe38fc",
        "md5": "74439c7a0c948a1849032237c3ad4fac",
        "justification": "Spotify Soloist playback daemon (v2.1.1_eb1e9e7f)",
    },
    "soloist_v2.1.1_8615071d": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_8615071d",
        "sha256": "f905e6f50e02f07e15ff0025b5f67d33fbce6f243ef8d1f71c0507dc80c601eb",
        "sha512": "ddc27015cdc8a4f6366cf686d754933030070c823dcfbbe65e530c8e1aa382a49fb5ab25688022024eb17f863a23a51b1f5bdd082219fb516da17faa3271d12c",
        "md5": "5c2249606e36c454cbaab624270b3847",
        "justification": "Spotify Soloist playback daemon (v2.1.1_8615071d)",
    },
    "soloist_v2.1.1_7d28a2fc": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_7d28a2fc",
        "sha256": "ac3f4c01d0657ce2a22ddc1c33eac4983a8a884e501dc5e7b175218b6d1663e8",
        "sha512": "0e594eab4c9ce80f874a23378b8862526d0d260d0987854874e893fe832ce63dc23deddd9b01231f0f9f133818449d0b397145354ba01bebc5ebf09ed1d18551",
        "md5": "5b247f3e2cc4bcbf5316a8d09623c60e",
        "justification": "Spotify Soloist playback daemon (v2.1.1_7d28a2fc)",
    },
}

_SOLOIST_X86_64_ALIGNED_BINS = {
    "soloist_aligned_v2.1.1_560d2fdb": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_560d2fdb",
        "sha256": "aae8aa9ad9484b8323ccdc29cb924106b367fa40c52444fc87be35b6f02760d9",
        "sha512": "a4d137190072646872fd4debd838949b41357560eca1d99ce01f7220546e0c338bf7810bbfd8b69195052cd6247e2956f68a253e26cf35e521aeb9e40f8d2099",
        "md5": "14df95960fc6d0e1b0c64032560ec8a3",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_560d2fdb)",
    },
    "soloist_aligned_v2.1.1_8729f9e6": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_8729f9e6",
        "sha256": "21a0ddb3d12bd3dae84e91613239badca8e13749acb4b7af07bb335d4c2d0d00",
        "sha512": "fb9461f2b8b2d892894fbece409954e1508481791bf0c4af70ce8a9ccb22f0718bc6f28197198cd515c4442e8f004791c8640f0a22a75327920cb571b77ecabb",
        "md5": "8ce257958ad652892d4a7a1a56ff51e1",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_8729f9e6)",
    },
    "soloist_aligned_v2.1.1_2861a589": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2861a589",
        "sha256": "015b44f579b06f75a845ea9d9a2e645b3ba86024a92ba74170e83c6e318da8a3",
        "sha512": "8e2bfcaf7266a81227aefb3c53f4b3f57516f9325ead22cffeb9178a192a036c6b9dc9f067bd8290f22f76d8711f313929b4ec9c42c11194493371c3c13434a4",
        "md5": "dc85bb44b2fd0496308deefddbc83341",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_2861a589)",
    },
    "soloist_aligned_v2.1.1_a17e4698": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_a17e4698",
        "sha256": "a4cbc0f4c367b2ab6dc61e5e2d1a11234da23fc909d7e19d363fedd185542863",
        "sha512": "5ad2690f03dee7dad30b62bfe6ba0afb21a3067b4ef0e24a82655c6dbf5a3d450f7eec009e169119587b66e97a043a8fdcc64745b61f39f49ca5d7ed1dd2c00d",
        "md5": "42e799e1ec306ce4f3fbe90c13d4e6d8",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_a17e4698)",
    },
    "soloist_aligned_v2.1.1_2ac3baf8": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_2ac3baf8",
        "sha256": "8d5ba92f24877f9b59ffe20393911ba1e34e70c324ef0d875d90e2dcddebe90d",
        "sha512": "f5b0eafb679ab44bd3defcac5222a4ffd8382ecec198d0dce65b4a959a891dde3829baff5e3d898cc8ff34b08cf1f1a48fd0973dd67ff5b7905e4d8d85687ec5",
        "md5": "8e78dc406745dd6e7e6200a03b737f7f",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_2ac3baf8)",
    },
    "soloist_aligned_v2.1.1_5f149ff3": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_5f149ff3",
        "sha256": "3c9dda404f105216e114f9847b95a7d6a9fb98f292b2b4993edaac6b603a0a26",
        "sha512": "6d69d3a782965041f74ab150428b3e1c0af8010af1c8fd9f76dbd4d82607d19390149981365849aa43a9f6f5dd01e9ffe2a257107e4193ded52d9bcecddcb68f",
        "md5": "7e8e04aee6f7d7e79fd92b083d9578a1",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_5f149ff3)",
    },
    "soloist_aligned_v2.1.1_88982ea4": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_88982ea4",
        "sha256": "d312703ac092d3ac56b7f7f51cfdfc1e73bf7bd122088cb99b1a4c037965d0af",
        "sha512": "ff3855255e14c31471f304bb0f6d23a32093a5e3229b6466ccc4a6008d81e5021109e3edc73bebebce409178676ee5f85cf8d97b88a49597327bce1248fd0daa",
        "md5": "8c277f519faee553c56561ca2062a8fa",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_88982ea4)",
    },
}

_SOLOIST_ARM64_BINS = {
    "soloist_v2.1.1_ce12a769": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_ce12a769",
        "sha256": "4af9e802ca911c8dca496a3f82f2e9583b4dfa7c47ce67a3fd8152c9c6659938",
        "sha512": "ca93021c729904148ccb065f5d803357f99381567c7974a20dbbc4fb262990e379b26868de11db6d8da2e3bcda265dbc95fda186198ef63ae3f2736ca7058d5b",
        "md5": "9539541844b9b8451d8e6002f5912767",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_ce12a769)",
    },
    "soloist_v2.1.1_1277e820": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_1277e820",
        "sha256": "5c17865def6315a29844167d3fb46501baa9f54117a3ca7fe59552bacb0d14f8",
        "sha512": "55e8855579b4b6a190cd292b31458dc7c4bcc3d9f670066d7b73337868c417a8b2454561099fb8aa2688ccedd3d90abcc9f14c8a022b878639d667ae5c5d7df1",
        "md5": "628b88eaa536d4708b03029405b94732",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_1277e820)",
    },
    "soloist_v2.1.1_d4854b4c": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_d4854b4c",
        "sha256": "1a75fa1575ec2502da12b3193bcbb0b48de1ba42a4c65ab1cb52591f80dffe27",
        "sha512": "6be14f43780eaa88f40579e600a3dab3c42b069bb022728113b7b039d50c6b69275af8abb4d02e673f6204adda7f76b2646216b71f2daa2d007a0f12f9f4a523",
        "md5": "5c3251a9d869a0b1fec878ce936c158b",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_d4854b4c)",
    },
    "soloist_v2.1.1_08a0e1fa": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_08a0e1fa",
        "sha256": "a6032daddf08e867478efcfda7700e3d3ab84b01f94f55fa0f52df361ccaa2b9",
        "sha512": "142e8848fa2cd620528448e84f57f053f2ff22fdd4742b9a5d20e7ec5b76b113ed3767f27967227b3c060372f5675a81f3c77c5d572b473bc315feba5dc6a75f",
        "md5": "c94f9a12b07dad0a6db3f295da5a4f1d",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_08a0e1fa)",
    },
    "soloist_v2.1.1_98853623": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_98853623",
        "sha256": "c82bb96ba6e42e819b3ce696bf7c25c00ec05e4f335dcf167577fc2a45b1d62b",
        "sha512": "43ce9c7f62e01ae787402cd9a45197cab8db2d6dc554b082d14813d3fe66279382e850a7450fa6e10e787612bc47fd74d918c1506d6f95d6697ca18aa4caf42f",
        "md5": "0da1d85fb0c92c4a12b13a75be8d4b0b",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_98853623)",
    },
    "soloist_v2.1.1_9a678528": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_9a678528",
        "sha256": "800edc1fdd5ffe1703fcd3cb9190b9d253ca935f173156f190898511d9886ebb",
        "sha512": "0146dd164da9c5b5dc54b86a1feef3fb39635f570187350418ed3c05ae3f9542928147fe61779e07da542bc518a632ffd0858a2c4c0c743107218bfb8875e91d",
        "md5": "0eba09c3ca2c810d02a2ab1d803d1094",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_9a678528)",
    },
    "soloist_v2.1.1_eea5400b": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_eea5400b",
        "sha256": "c362ab5a18412ec92fd1aa17cfb749f5676951709ac26ed2174c2fa5987af1db",
        "sha512": "52022dcfe367d6595837cc5097d41aee2cc0d627cdf3e75fff159383bc963cd7238571f7c13cbfb6e73d0f08c39b8bd4a2838f0c80ecdd1b4ce7c54564964e1c",
        "md5": "8a6a9eadb0deb067e3130cee929f2aa2",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_eea5400b)",
    },
}

_SOLOIST_ARM64_ALIGNED_BINS = {
    "soloist_aligned_v2.1.1_ce12a769": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_ce12a769",
        "sha256": "4af9e802ca911c8dca496a3f82f2e9583b4dfa7c47ce67a3fd8152c9c6659938",
        "sha512": "ca93021c729904148ccb065f5d803357f99381567c7974a20dbbc4fb262990e379b26868de11db6d8da2e3bcda265dbc95fda186198ef63ae3f2736ca7058d5b",
        "md5": "9539541844b9b8451d8e6002f5912767",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_ce12a769)",
    },
    "soloist_aligned_v2.1.1_1277e820": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_1277e820",
        "sha256": "5c17865def6315a29844167d3fb46501baa9f54117a3ca7fe59552bacb0d14f8",
        "sha512": "55e8855579b4b6a190cd292b31458dc7c4bcc3d9f670066d7b73337868c417a8b2454561099fb8aa2688ccedd3d90abcc9f14c8a022b878639d667ae5c5d7df1",
        "md5": "628b88eaa536d4708b03029405b94732",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_1277e820)",
    },
    "soloist_aligned_v2.1.1_d4854b4c": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_d4854b4c",
        "sha256": "1a75fa1575ec2502da12b3193bcbb0b48de1ba42a4c65ab1cb52591f80dffe27",
        "sha512": "6be14f43780eaa88f40579e600a3dab3c42b069bb022728113b7b039d50c6b69275af8abb4d02e673f6204adda7f76b2646216b71f2daa2d007a0f12f9f4a523",
        "md5": "5c3251a9d869a0b1fec878ce936c158b",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_d4854b4c)",
    },
    "soloist_aligned_v2.1.1_08a0e1fa": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_08a0e1fa",
        "sha256": "a6032daddf08e867478efcfda7700e3d3ab84b01f94f55fa0f52df361ccaa2b9",
        "sha512": "142e8848fa2cd620528448e84f57f053f2ff22fdd4742b9a5d20e7ec5b76b113ed3767f27967227b3c060372f5675a81f3c77c5d572b473bc315feba5dc6a75f",
        "md5": "c94f9a12b07dad0a6db3f295da5a4f1d",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_08a0e1fa)",
    },
    "soloist_aligned_v2.1.1_98853623": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_98853623",
        "sha256": "c82bb96ba6e42e819b3ce696bf7c25c00ec05e4f335dcf167577fc2a45b1d62b",
        "sha512": "43ce9c7f62e01ae787402cd9a45197cab8db2d6dc554b082d14813d3fe66279382e850a7450fa6e10e787612bc47fd74d918c1506d6f95d6697ca18aa4caf42f",
        "md5": "0da1d85fb0c92c4a12b13a75be8d4b0b",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_98853623)",
    },
    "soloist_aligned_v2.1.1_9a678528": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_9a678528",
        "sha256": "800edc1fdd5ffe1703fcd3cb9190b9d253ca935f173156f190898511d9886ebb",
        "sha512": "0146dd164da9c5b5dc54b86a1feef3fb39635f570187350418ed3c05ae3f9542928147fe61779e07da542bc518a632ffd0858a2c4c0c743107218bfb8875e91d",
        "md5": "0eba09c3ca2c810d02a2ab1d803d1094",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_9a678528)",
    },
    "soloist_aligned_v2.1.1_eea5400b": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_eea5400b",
        "sha256": "c362ab5a18412ec92fd1aa17cfb749f5676951709ac26ed2174c2fa5987af1db",
        "sha512": "52022dcfe367d6595837cc5097d41aee2cc0d627cdf3e75fff159383bc963cd7238571f7c13cbfb6e73d0f08c39b8bd4a2838f0c80ecdd1b4ce7c54564964e1c",
        "md5": "8a6a9eadb0deb067e3130cee929f2aa2",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_eea5400b)",
    },
}

_SOLOIST_ARM32_BINS = {
    "soloist_v2.1.1_aa7206f0": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_aa7206f0",
        "sha256": "a8d81fbe008dbd26ac08f0f3fb09e9c12aa7119e6df8695bf95c8a3a4006d439",
        "sha512": "e785d220e05051c5d66fa5f37294b9824f5c80335bb578e097e39958a705aee5d8dd30f286247cc337c504f38efc1e16e1c4dd59dceee04c973e686317acc256",
        "md5": "bc2f139dc5fca805a8e3e7225ad66bd9",
        "justification": "Spotify Soloist playback daemon for Linux arm32 (v2.1.1_aa7206f0)",
    },
    "soloist_v2.1.1_4afc1914": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_4afc1914",
        "sha256": "0c080919df538f641954342b8edcaf4b3ffd2ba2c91e37743cb106ded578c665",
        "sha512": "65a738bac74e8b6b6308a1e05f2b70285ea87338e19191475712cc8fdb5efa9e97758223f54960a4acaa43ea9366ad157051ae18c732cdf55da027a776b845f5",
        "md5": "28e83cb8585e871e95b94667a697da56",
        "justification": "Spotify Soloist playback daemon for Linux arm32 (v2.1.1_4afc1914)",
    },
    "soloist_v2.1.1_55ef57ed": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_55ef57ed",
        "sha256": "a9d3cb0f2f1f953c284e56641a3bf7281e3e3a6c644b5369ce33c75f23a80c43",
        "sha512": "fa530e71548a2ad93afb5d4e77c434cc00f82a03c7255d99b4ca53ceb63a841920e2ae8cd76fea2ee10a3b22e6173c4510232d60d0690126a0e4c49e96b3a13d",
        "md5": "c728b8dafa7d6bd4e653f3672bf644e0",
        "justification": "Spotify Soloist playback daemon for Linux arm32 (v2.1.1_55ef57ed)",
    },
    "soloist_v2.1.1_6e129be3": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_6e129be3",
        "sha256": "adbd4aa39ad60eef05e7fb0c26f7902bc85b5dea556c2b2b27220a0f8381109d",
        "sha512": "3fe40c5d6c20955db1d9dc8c0fd8db1889437607ff35e94896766cc67db7d43a55f4158360b245ea2cbed499d7c071ce5fe95aa7952f5745a38831e56b6c95d3",
        "md5": "35b60bdd7f40bc364a993b9e0aa93fd0",
        "justification": "Spotify Soloist playback daemon for Linux arm32 (v2.1.1_6e129be3)",
    },
    "soloist_v2.1.1_0982e7dd": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_0982e7dd",
        "sha256": "a6cb8715ad6d1a587682c8f4bfb31d02b6564380f6014fe9137c6e3a3f80f706",
        "sha512": "3d200730409a7af3ba969c92779488660e0a6b3b8dd059cc0bb6427c815fec1dbb0a919d725883d96f19a1c2282e4dd7e79c383da263aaf37c82797b042bee7c",
        "md5": "c2d06af64c049b5583858d97cc82ee11",
        "justification": "Spotify Soloist playback daemon for Linux arm32 (v2.1.1_0982e7dd)",
    },
    "soloist_v2.1.1_498589b9": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_498589b9",
        "sha256": "71e378cd678f7d0695f25b91f33789036e0ecef7ea12d1a076e7bd585572563e",
        "sha512": "b281ef50ca55fbd2413099b5b06dd200ff8d98d2a2593b65ee59c6b248a2ee6e988e3e80bbfc7237a8b7d0cf17203e133089d79aa631a4ef50a3153d651f4aa6",
        "md5": "a98ec5937e8d89beb209ef5eb115854e",
        "justification": "Spotify Soloist playback daemon for Linux arm32 (v2.1.1_498589b9)",
    },
    "soloist_v2.1.1_613ec929": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_613ec929",
        "sha256": "99b072e7f9eb5c0234c80ee9bdde090e3f6d29e1c11f2e02f7a3a31e7289fb49",
        "sha512": "562746f47ccb080892b3f20c12606bf2809827bb3cf53132d5230faafe25a912cff42b19935c5b627041a2904605476e8b79026f4225a0b8497638f0b063233b",
        "md5": "52db54f1b025611dbcaf98da8092275c",
        "justification": "Spotify Soloist playback daemon for Linux arm32 (v2.1.1_613ec929)",
    },
}

_SOLOIST_OSX_ARM64_BINS = {
    "soloist_v2.1.1_2a8ce616": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2a8ce616",
        "sha256": "6d9643baf00cdf1ce6a4eeb74ace4ec8dac423c2a1afd96ca62ca69c25e6d785",
        "sha512": "295156bc9f2929303bbf13e703bb41e750e15c64bb505dde12d0c69839e44b23e7a9ac9fb5e31f8277fe326b8df24656ce5a942688b9a0951d3b016321bc549b",
        "md5": "10c69d3566cbac6b9cd5af4d448e3da1",
        "justification": "Spotify Soloist playback daemon for macOS arm64 (v2.1.1_2a8ce616)",
    },
    "soloist_v2.1.1_e52c2519": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_e52c2519",
        "sha256": "1f2d47731bfdb170a34c143663e0602d9d09736711c34084d22b60a1def0950c",
        "sha512": "3972703d4bae4338968e9d56fa9256641db17f7e5d0646de107d2d89a9c5440b11c27df62ea992f597b230cf80b031d4f910f047d7c78a958e296ef3c230d1e7",
        "md5": "7577dfa6568f7b761861de37f55a99d9",
        "justification": "Spotify Soloist playback daemon for macOS arm64 (v2.1.1_e52c2519)",
    },
    "soloist_v2.1.1_af87adf6": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_af87adf6",
        "sha256": "d18d316591263067b9012edca0b758fcf8bb3b6a38012c74c2b64984ec28d447",
        "sha512": "86756e16a44ba997bbbab7f7611db0780f3acadd61b0bb3f4ef811e85b2e5cd97cd22446610ad1a8f4a13b842bec0a474f705f08a6c8e4771706bc2264ef3c1d",
        "md5": "1355bd135eefaa4883958856cf379fc8",
        "justification": "Spotify Soloist playback daemon for macOS arm64 (v2.1.1_af87adf6)",
    },
    "soloist_v2.1.1_00b57133": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_00b57133",
        "sha256": "ca6f0ecfa271785a450a94e2aea579f4db398b9d768aef8984afa2c54f039836",
        "sha512": "1adc26bf49c856fa276722734cb79ebc9091c83df97e4cce29404169dda6360a19c7bb15302c52c46a64718a602267773a64af9284f48f97b8f0d73aed8b6330",
        "md5": "2a5f158c7e1249af8760ddd457efac82",
        "justification": "Spotify Soloist playback daemon for macOS arm64 (v2.1.1_00b57133)",
    },
    "soloist_v2.1.1_2cf9aa95": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2cf9aa95",
        "sha256": "d18fc097e39e8c65825c0d431bbde80207f4aa3d7267b265b27801fe6a298c88",
        "sha512": "54ec058c1bd9b5c6387f4f283fc5defd2fd982596511b7e8bda697e9081cd51e44cd487394c0951e603c4366589957a74fbbbe28f4f13be30d31b9f987db4a23",
        "md5": "c1f8727caeaa12ce0f6a725d27a5b89e",
        "justification": "Spotify Soloist playback daemon for macOS arm64 (v2.1.1_2cf9aa95)",
    },
    "soloist_v2.1.1_05ff11fd": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_05ff11fd",
        "sha256": "1c8f9bb5b906939be46e1d78d83d01b5d7ccf606836a211dfc887ef996aad5ed",
        "sha512": "32916e406953a23452198850c8ebd793a1c879fd9326811399023b8f1c979bd761f33c742712d6ae325c5cb3be11a49de441b59aee23862f9286032d3af8ce36",
        "md5": "ef5a8404a566fd8fe2e347ceaa1cb369",
        "justification": "Spotify Soloist playback daemon for macOS arm64 (v2.1.1_05ff11fd)",
    },
    "soloist_v2.1.1_2a2929ef": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_2a2929ef",
        "sha256": "d2e91550366798f6be07016d50a7e3ea914c93323ee98f2534c2cf59382e67e9",
        "sha512": "77028f2fad80e796e020c5d07f37e1e6a5d2f17eb440126ae4dc3787dadef6e8553b9cb38114b7f598af6693b1df00d579cfb9d93d4ef4181b35c2ff09449c66",
        "md5": "4d72fb9df2210aa1bd38839fb816846d",
        "justification": "Spotify Soloist playback daemon for macOS arm64 (v2.1.1_2a2929ef)",
    },
}

_SOLOIST_WINDOWS_X86_64_BINS = {
    "soloist_v2.1.1_f8c56c13": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_f8c56c13",
        "sha256": "9a6ef9ff3d2c5fc37da1d06cbb70e16e57c491ac9fe621ec597650b1aa8847fa",
        "sha512": "d2b824f1a42b82625d88df4fb8e81c496d60d667ed7b5271847cfaa41b18659b6f427cca34081d6fb862f6e10284e6242b2d7c479fec8918ac91a706695bb6af",
        "md5": "c12ed3edbcf016b2a1dcc76bbac9e503",
        "justification": "Spotify Soloist playback daemon for Windows x86_64 (v2.1.1_f8c56c13)",
    },
    "soloist_v2.1.1_0df59ad8": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_0df59ad8",
        "sha256": "443ad077b970b26b8221ba7e53782a955531b7d9d0b6be57542a975ffb3f9a9d",
        "sha512": "f34655c7b2a1eba09fabde3e4dcbab77230a3232c551a9d9294189f0178c88d96ba353b63b8799094d0edce2852765327cd7b6a93bb27d9dbdf6f58ef8115711",
        "md5": "bf26da7d0d76bc5c3a7461323f8419fe",
        "justification": "Spotify Soloist playback daemon for Windows x86_64 (v2.1.1_0df59ad8)",
    },
    "soloist_v2.1.1_a28716d1": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_a28716d1",
        "sha256": "f8c1ad5e460e87246aee35fad70872c850b24e6a6fb524255afa25f8f9c7cebc",
        "sha512": "3b10e6b21204fca883325b3183e130b87df053fca5ddf5b65f1e073148c04401beba704e593116b78959c3476e5ae0c10cc4772b6a342627c96428644c8c562d",
        "md5": "91207966b21c3d0233a84ac7cc40b21c",
        "justification": "Spotify Soloist playback daemon for Windows x86_64 (v2.1.1_a28716d1)",
    },
    "soloist_v2.1.1_89abfed2": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_89abfed2",
        "sha256": "99cf18ef529ee7a4f6b31368167485b253000a6a161d4f5be6d3d504d4977805",
        "sha512": "d769985b265f7ab71333b1e62a4e6cdc148f318519eac651cde605995b2fb849e885c0fa0d2ab8cb555d219417ca4873dc85c33481e41998a3d02fccba43336b",
        "md5": "d697c700bb89be9b4e96899525dc4969",
        "justification": "Spotify Soloist playback daemon for Windows x86_64 (v2.1.1_89abfed2)",
    },
    "soloist_v2.1.1_0fc7b0f3": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_0fc7b0f3",
        "sha256": "87bbef732332ccc5540ffc70c9e1d7a87c8c253f3da40499de9e9d910a20c527",
        "sha512": "126003b4ceb828bc02e60b9065e47b0487260f9e006a90f4b0e9c0bdfeb4ee2531236b9c2f0b8b8af98119b62628ce8a9c9dfcc73beb35d57e1ff655f1c31345",
        "md5": "50cba94959210f31197dfe1a3ec77a46",
        "justification": "Spotify Soloist playback daemon for Windows x86_64 (v2.1.1_0fc7b0f3)",
    },
    "soloist_v2.1.1_49737c61": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_49737c61",
        "sha256": "a6ccb2fa57125e6bc684b96f7f4dbd56bf071daed1731167caf61c0e66916086",
        "sha512": "6102756e5f5048532f689f6db69d64495e6e9a5ed02cccb7b013eb25a6c950676d605a33f51748fa18294e38c8a9a09d4bbc2a0fecddc7c16a8f0cd6f17ccea7",
        "md5": "2778f55827e5eebf505e351240e47a48",
        "justification": "Spotify Soloist playback daemon for Windows x86_64 (v2.1.1_49737c61)",
    },
    "soloist_v2.1.1_0166592f": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_0166592f",
        "sha256": "10f94284c2f0dc28bd39cb26f01ffdfb76084270b7f56ca365cc2ad65d00cfe5",
        "sha512": "b6a9beaf4cca2965d6bebd94bbba431ecb8f643eaf1d5fff5f1245f9eadd9b458ba859f784d584cfa02834aef2625b8b9fa5a832c7a56e61061c5de99d4df121",
        "md5": "ecfedf140ebd5d125d3c0928978983d3",
        "justification": "Spotify Soloist playback daemon for Windows x86_64 (v2.1.1_0166592f)",
    },
}

_AAUDIO_SINK_BIN = {
    "path": "{DATA_DIR}/bin/aaudio_sink",
    "bundle_file": "aaudio_sink",
    "justification": "AAudio shared-memory audio sink for Spotify Soloist on Android x86_64",
}

_AAUDIO_SINK_ARM64_BIN = {
    "path": "{DATA_DIR}/bin/aaudio_sink",
    "bundle_file": "aaudio_sink",
    "justification": "AAudio shared-memory audio sink for Spotify Soloist on Android arm64",
}

rust_extension(
    name = "spotify",
    package_name = "app.moosync.spotify",
    srcs = glob(["src/**/*.rs"]),
    allowed_hosts = [
        "*",
    ],
    allowed_paths = {
        "{EXT_DIR}": "/ext",
        "{DATA_DIR}/bin": "/cache/bin",
        "{DATA_DIR}/glibc": "/cache/glibc",
        "{DATA_DIR}/soloist_data": "/cache/soloist_data",
    },
    platforms = {
        "universal": {
            "binaries": _SOLOIST_X86_64_BINS |
                        _SOLOIST_ARM64_BINS |
                        _SOLOIST_ARM32_BINS |
                        _SOLOIST_OSX_ARM64_BINS |
                        _SOLOIST_WINDOWS_X86_64_BINS,
        },
        "android/x86_64": {
            "data": [
                "//spotify/glibc:glibc_x86_64_tar_gz",
                "//spotify/aaudio_sink:aaudio_sink",
            ],
            "binaries": _SOLOIST_X86_64_BINS | _SOLOIST_X86_64_ALIGNED_BINS | {
                "aaudio_sink": _AAUDIO_SINK_BIN,
            },
        },
        "android/aarch64": {
            "data": [
                "//spotify/glibc:glibc_arm64_tar_gz",
                "//spotify/aaudio_sink:aaudio_sink",
            ],
            "binaries": _SOLOIST_ARM64_BINS | _SOLOIST_ARM64_ALIGNED_BINS | {
                "aaudio_sink": _AAUDIO_SINK_ARM64_BIN,
            },
        },
    },
    scopes = [
        PROVIDER_SCOPES.ACCOUNTS,
        PROVIDER_SCOPES.SEARCH,
        PROVIDER_SCOPES.PLAYLIST_SONGS,
        PROVIDER_SCOPES.PLAYLISTS,
        PROVIDER_SCOPES.ARTIST_SONGS,
        PROVIDER_SCOPES.ALBUM_SONGS,
        PROVIDER_SCOPES.RECOMMENDATIONS,
        PROVIDER_SCOPES.PLAYBACK_DETAILS,
        PROVIDER_SCOPES.PLAYER_PROVIDER,
        PROVIDER_SCOPES.ANALYTICS,
    ],
    display_name = "Spotify",
    edition = "2024",
    icon = "assets/icon.png",
    version = "0.1.26",
    deps = [
        "@spotify_crates//:chrono",
        "@spotify_crates//:flate2",
        "@spotify_crates//:futures",
        "@spotify_crates//:hmac",
        "@spotify_crates//:oauth2",
        "@spotify_crates//:object",
        "@spotify_crates//:regex",
        "@spotify_crates//:reqwest",
        "@spotify_crates//:rspotify",
        "@spotify_crates//:serde",
        "@spotify_crates//:serde_json",
        "@spotify_crates//:sha1",
        "@spotify_crates//:tar",
        "@spotify_crates//:url",
        "@spotify_crates//:zip",
    ],
)

moounit_test(
    name = "test",
    timeout = "long",
    srcs = ["test.py"],
    data = glob([".env"], allow_empty = True),
    debug = True,
    extension = ":spotify",
)

rust_library(
    name = "elf_align_lib",
    srcs = ["src/soloist/elf_align.rs"],
    edition = "2024",
    deps = [
        "@spotify_crates//:object",
    ],
)

rust_binary(
    name = "elf_align_cli",
    srcs = ["tools/elf_align_cli.rs"],
    edition = "2024",
    deps = [
        ":elf_align_lib",
    ],
)

rust_library(
    name = "soloist_binary_paths",
    srcs = ["src/soloist/binary_paths.rs"],
    edition = "2024",
    deps = [
        "@spotify_crates//:sha1",
    ],
)

rust_test(
    name = "soloist_binary_paths_test",
    srcs = ["tests/soloist_binary_paths_test.rs"],
    edition = "2024",
    deps = [
        ":elf_align_lib",
        ":soloist_binary_paths",
    ],
)

py_binary(
    name = "update_hashes",
    srcs = ["tools/update_hashes.py"],
    data = [":elf_align_cli"],
    env = {"ELF_ALIGN_BIN": "$(rootpath :elf_align_cli)"},
)

py_test(
    name = "update_hashes_test",
    srcs = [
        "tools/update_hashes.py",
        "tools/update_hashes_test.py",
    ],
    data = [":elf_align_cli"],
    env = {"ELF_ALIGN_BIN": "$(rootpath :elf_align_cli)"},
    main = "tools/update_hashes_test.py",
)

rust_test(
    name = "elf_align_test",
    srcs = ["src/soloist/elf_align.rs"],
    edition = "2024",
    deps = [
        "@spotify_crates//:object",
    ],
)

rust_library(
    name = "soloist_parser",
    srcs = ["src/soloist/parser.rs"],
    edition = "2024",
)

rust_test(
    name = "soloist_parser_test",
    srcs = ["tests/soloist_parser_test.rs"],
    edition = "2024",
    deps = [":soloist_parser"],
)

rust_library(
    name = "soloist_prefs",
    srcs = ["src/soloist/prefs.rs"],
    edition = "2024",
)

rust_test(
    name = "soloist_prefs_test",
    srcs = ["tests/soloist_prefs_test.rs"],
    edition = "2024",
    deps = [":soloist_prefs"],
)

rust_test(
    name = "soloist_provision_test",
    srcs = [
        "src/soloist/provision_state.rs",
        "tests/soloist_provision_test.rs",
    ],
    crate_root = "tests/soloist_provision_test.rs",
    edition = "2024",
)

rust_test(
    name = "soloist_state_test",
    srcs = [
        "src/soloist/protocol.rs",
        "src/soloist/state.rs",
        "tests/soloist_state_test.rs",
    ],
    crate_root = "tests/soloist_state_test.rs",
    edition = "2024",
    deps = [
        "@spotify_crates//:serde",
        "@spotify_crates//:serde_json",
    ],
)

rust_library(
    name = "recommendations_helper",
    srcs = ["src/recommendations/helper.rs"],
    edition = "2024",
)

rust_test(
    name = "recommendations_helper_test",
    srcs = ["tests/recommendations_helper_test.rs"],
    edition = "2024",
    deps = [":recommendations_helper"],
)

rust_library(
    name = "spotapi_helpers",
    srcs = ["src/spotapi/helpers.rs"],
    edition = "2024",
    deps = [
        "@spotify_crates//:hmac",
        "@spotify_crates//:regex",
        "@spotify_crates//:sha1",
    ],
)

rust_test(
    name = "spotapi_test",
    srcs = ["tests/spotapi_test.rs"],
    edition = "2024",
    deps = [":spotapi_helpers"],
)

rust_library(
    name = "guidance_helper",
    srcs = ["src/guidance.rs"],
    edition = "2024",
)

rust_test(
    name = "guidance_test",
    srcs = ["tests/guidance_test.rs"],
    edition = "2024",
    deps = [":guidance_helper"],
)

rust_library(
    name = "spotify_matching",
    srcs = ["src/matching.rs"],
    edition = "2024",
    deps = [
        "@spotify_crates//:url",
    ],
)

rust_test(
    name = "matching_test",
    srcs = ["tests/matching_test.rs"],
    edition = "2024",
    deps = [":spotify_matching"],
)

rust_library(
    name = "url_parser",
    srcs = ["src/url_parser.rs"],
    edition = "2024",
    deps = [
        "@spotify_crates//:url",
    ],
)

rust_test(
    name = "url_parser_test",
    srcs = ["tests/url_parser_test.rs"],
    edition = "2024",
    deps = [":url_parser"],
)

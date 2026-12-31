load("@extensions_sdk//:defs.bzl", "PROVIDER_SCOPES", "rust_extension")
load("@extensions_sdk//moounit:defs.bzl", "moounit_test")
load("@rules_python//python:defs.bzl", "py_binary", "py_test")
load("@rules_rust//rust:defs.bzl", "rust_binary", "rust_library", "rust_test")

package(default_visibility = ["//visibility:public"])

_SOLOIST_X86_64_BINS = {
    "soloist_v2.1.1_54273cd5": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_54273cd5",
        "sha256": "73c248027d07303b2a2f804087da5af6b4c5cbe29d0d565988542e59c62a6a78",
        "sha512": "2327ff81deb3a144ba5c09b92588b8a1c8cb664b2cf277f6e8fbe544b45c923582dea049895afb535592c86165628b4a80fa5dec2021a0d71281de49f4ffdcdb",
        "md5": "84dd3294d1a83f57c302c054aaa3317f",
        "justification": "Spotify Soloist playback daemon (v2.1.1_54273cd5)",
    },
    "soloist_v2.1.1_e02b3791": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_e02b3791",
        "sha256": "07f6198aa47544647a79d5200ad03cbec01ebff6c2dcdff3cad5b53f59e18f73",
        "sha512": "ef2f755c1a4f56169ed2dfd2ab42545fe9963f264cc35a5ca6ddb19698248c3c6f7882df287ebe885e0d18f4c75b7dd4eb698fcaffd6a3bb2930d1f63bf2c901",
        "md5": "592f072e8330fd31ead6700dd281a8c1",
        "justification": "Spotify Soloist playback daemon (v2.1.1_e02b3791)",
    },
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
}

_SOLOIST_X86_64_ALIGNED_BINS = {
    "soloist_aligned_v2.1.1_209e7ec6": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_209e7ec6",
        "sha256": "69dee9c28de0948de827959759b30ebdc7870e783e77b179e1c5558df059806a",
        "sha512": "afad439d5e50075addc46c5956d39575bcfb837f6a30ac77eba23672a90050a8d4de4e33cabea7b79639772894d6501f36fd1f69fac78932c2c739f3590e37a8",
        "md5": "7265988a11abd2c6b32fc92015df746b",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_209e7ec6)",
    },
    "soloist_aligned_v2.1.1_3b416162": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_3b416162",
        "sha256": "3e17c92885025c375580f6bcda72f79b0f190e20dcf1f9fc84b0d7b51a033472",
        "sha512": "d9b41c3ca553d6831182e7d7237572fb0b6401f9872f5e96a746321e8adc40fc4f4900f7581898abab82d879c4eca8c76aec581b0ad961896819dab5c3fe04cc",
        "md5": "2a9c00de85b86924636eab25c969e240",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android x86_64 (v2.1.1_3b416162)",
    },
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
}

_SOLOIST_ARM64_BINS = {
    "soloist_v2.1.1_3f230a07": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_3f230a07",
        "sha256": "f0025b3aaa6630842495e2143aed1c76721d56f5a7d69a9659df3b05c09735db",
        "sha512": "aad84856b96bc9d22f79b06399ee54fbffad31e9c2533db7312b02aeb960984a41f4815fc712ce7b8910411066fcd17998bd5c3335ce1173abaf7240039586e1",
        "md5": "298e00a6ab1c8b657671b39b18ef6dae",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_3f230a07)",
    },
    "soloist_v2.1.1_84fff2cb": {
        "path": "{DATA_DIR}/bin/soloist_v2.1.1_84fff2cb",
        "sha256": "479f9508e2024346c3fbe25c31d7a12f5048a5fdddab43339808bdbf3bbf410f",
        "sha512": "0a917e1717cbdde0fa43efe38cd88173c612e72c7f806f867416433bf3a6f9be452c93841bda700d44099d36e413fe74d5b090896d96526008337ec39d3bd9a5",
        "md5": "3b7e859d73bfc792d0cc199fb775bdaf",
        "justification": "Spotify Soloist playback daemon for Android arm64 (v2.1.1_84fff2cb)",
    },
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
}

_SOLOIST_ARM64_ALIGNED_BINS = {
    "soloist_aligned_v2.1.1_3f230a07": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_3f230a07",
        "sha256": "f0025b3aaa6630842495e2143aed1c76721d56f5a7d69a9659df3b05c09735db",
        "sha512": "aad84856b96bc9d22f79b06399ee54fbffad31e9c2533db7312b02aeb960984a41f4815fc712ce7b8910411066fcd17998bd5c3335ce1173abaf7240039586e1",
        "md5": "298e00a6ab1c8b657671b39b18ef6dae",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_3f230a07)",
    },
    "soloist_aligned_v2.1.1_84fff2cb": {
        "path": "{DATA_DIR}/bin/soloist_aligned_v2.1.1_84fff2cb",
        "sha256": "479f9508e2024346c3fbe25c31d7a12f5048a5fdddab43339808bdbf3bbf410f",
        "sha512": "0a917e1717cbdde0fa43efe38cd88173c612e72c7f806f867416433bf3a6f9be452c93841bda700d44099d36e413fe74d5b090896d96526008337ec39d3bd9a5",
        "md5": "3b7e859d73bfc792d0cc199fb775bdaf",
        "justification": "16KB-aligned Spotify Soloist playback daemon for Android arm64 (v2.1.1_84fff2cb)",
    },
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
    version = "0.1.24",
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

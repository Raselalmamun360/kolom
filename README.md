<div align="center">

# কলম

**বাংলা ভাষায় লেখা প্রোগ্রামিং ভাষা**

কীওয়ার্ড, টাইপ, ত্রুটি-বার্তা — সবই বাংলায়। অনূদিত কোনো ভাষা নয়, শুরু থেকেই বাংলাভাষীদের জন্য ডিজাইন করা।

[শুরু করুন](docs/getting-started.md) · [টিউটোরিয়াল](docs/tutorial.md) · [স্পেসিফিকেশন](docs/language.md)

</div>

---

```kolom
ইম্পোর্ট লেখা

ফাংশন অভিবাদন(লেখা নাম) -> লেখা {
    রিটার্ন "স্বাগতম, " + লেখা.বড়হাতের(নাম)
}

অ্যাপ {
    ধরি নামসমূহ = ["রহিম", "করিম"]

    প্রতি (নাম : নামসমূহ) {
        লেখো(অভিবাদন(নাম))
    }
}
```

```console
$ kolom চালাও অভিবাদন.ক
স্বাগতম, রহিম
স্বাগতম, করিম
```

---

## কেন কলম

- **সম্পূর্ণ বাংলা** — `ধরি`, `যদি`, `রিটার্ন`, `লেখো`। ত্রুটি-বার্তাও বাংলায়।
- **নেটিভ কম্পাইলার** — সরাসরি মেশিন কোড। **কোনো C কম্পাইলার, Visual Studio বা Rust ইনস্টল করার দরকার নেই** — কলম নিজের কোড জেনারেটর ও লিংকার নিজেই বহন করে।
- **দ্রুত শেখা** — টাইপ ইনফারেন্স, পরিচিত সিনট্যাক্স। বাংলা (`২৫`) ও ইংরেজি (`25`) দুই ধরনের সংখ্যাই চলে।
- **নিরাপদ মেমরি, GC ছাড়া** — ওনারশিপ ও মুভ মডেল; শেয়ার করা স্টেটের জন্য রেফারেন্স কাউন্টিং।
- **UI ভাষার অংশ** — আলাদা লাইব্রেরি ছাড়াই নেটিভ উইন্ডো, বাটন, ক্যানভাস।

## দ্রুত শুরু

```console
kolom নতুন আমার_প্রকল্প                # নতুন প্রকল্প
kolom চালাও আমার_প্রকল্প/main.ক         # চালাও (ইন্টারপ্রিটেড)
kolom বিল্ড আমার_প্রকল্প/main.ক          # নেটিভ বাইনারি তৈরি করো
kolom বিল্ড আমার_প্রকল্প/main.ক linux    # Linux-এর জন্য ক্রস-কম্পাইল
```

ইনস্টল ও PATH সেট করার নির্দেশনা — [`docs/getting-started.md`](docs/getting-started.md)।

## একটি জানালা

```kolom
ফাংশন চাপা_হলো() -> ফাঁকা {
    লেখো("বাটন চাপা হয়েছে")
}

অ্যাপ গণক {
    ডিসপ্লে {
        টেক্সট("স্বাগতম")
        সারি() {
            বাটন("চাপুন", চাপা_হলো)
        }
    }
}
```

## অবস্থা

**বর্তমান CLI সংস্করণ ১.০.০** — v2.0 (সেলফ-হোস্টেড টুলচেইন) এখনো কাজ চলছে; v2.0 সম্পন্ন বা রিলিজ হয়নি।

| | অবস্থা |
|---|---|
| ইন্টারপ্রেটার (`চালাও`) | ✅ |
| নেটিভ কম্পাইলার (`বিল্ড`) | ✅ Windows x64, Linux x64 (স্ট্যাটিক musl), Android aarch64 (স্ট্যাটিক, NDK লাগে) |
| স্ট্যান্ডার্ড লাইব্রেরি | ✅ ১৪/১৪ মডিউল (নতুন `সিস্টেম`, প্লাস `সাজাও` বিল্ট-ইন ও `সময়`-এর ক্যালেন্ডার ফাংশন) |
| নেটিভ UI ও গ্রাফিক্স | ✅ Windows |
| Linux/Android নেটিভ UI | ⏳ পরিকল্পিত (কনসোল মোড কাজ করে) |
| macOS | ⏳ পরিকল্পিত |
| VS Code সিনট্যাক্স হাইলাইটিং | ✅ [`editors/vscode`](editors/vscode) |
| LSP (ত্রুটি) | ✅ `kolom-lsp` — VS Code এক্সটেনশনে wire করা, লাইভ ত্রুটি দেখায় |
| বিল্ট-ইন এডিটর (`কলম পাতা`) | ✅ লাইভ ত্রুটি + Ctrl+R চালাও, C কম্পাইলার লাগে না |
| প্যাকেজ ম্যানেজার (KPM) | ✅ `kolom যোগ`/`ইনস্টল`/`মুছো` — git URL, কমিটে পিন করা; কোয়ালিফায়েড কল (`প্যাকেজ.ফাংশন()`), নাম-সংঘর্ষ কম্পাইল-টাইমে অসম্ভব |

### v2.0 অগ্রগতি (কোড-ভিত্তিক, ২০২৬-১২-০৫)

| মেট্রিক | বর্তমান ফল |
|---|---:|
| Workspace test | `cargo test --workspace --no-fail-fast` — ১৬৪ পাস, ০ ব্যর্থ (৪২টি test target) |
| Interpreter golden fixture | ৭২/৭২ পাস |
| Rust implementation (`crates/`) | ৪৪টি tracked `.rs` ফাইল, ২৯,৯১০ লাইন |
| Kolom source (`.ক`, পুরো repository) | ১৫৮টি tracked ফাইল, ৭,২৪৪ লাইন (tests/examples-সহ) |

এই সংখ্যাগুলো ২০২৬-১২-০৫-এর snapshot; এগুলো release-completion percentage নয়। Match statement checking/execution এবং `এবং`/`অথবা` short-circuiting এখন interpreter ও native backend-এ আছে। M6-এর narrow self-hosted AST → native backend acceptance যাচাই হয়েছে; সম্পূর্ণ compiler bootstrap/parity, broader self-hosted sema, generic interpreter extern, `প্রতি`-তে tuple pattern, tuple indexing এবং interpreter-এর complex lvalue এখনো বাকি। বিস্তারিত acceptance criteria [`docs/roadmap.md` §১৪](docs/roadmap.md) এবং [`docs/self-hosting-plan.md`](docs/self-hosting-plan.md)-এ।

## কীভাবে কাজ করে

```text
সোর্স (.ক) → লেক্সার → পার্সার → AST → সিমান্টিক অ্যানালাইসিস
                                            ↓
                    ইন্টারপ্রেটার  ←────────┴────────→  Cranelift কোডজেন
                    (কলম চালাও)                          ↓
                                                    অবজেক্ট ফাইল
                                                         ↓
                                              rust-lld (লিংকার)
                                                         ↓
                                                   নেটিভ .exe
```

কোনো ধাপেই C কম্পাইলার লাগে না। **Cranelift** সরাসরি মেশিন কোড তৈরি করে, আর বান্ডলড **rust-lld** সেটিকে এক্সিকিউটেবলে পরিণত করে। বিতরণযোগ্যতার জন্য কলম MinGW-w64 (GNU) ABI টার্গেট করে — কারণ Microsoft-এর `Redist.txt` তাদের `.lib` ফাইল বিতরণের অনুমতি দেয় না।

কম্পাইলারের বিস্তারিত — [`docs/compiler.md`](docs/compiler.md)।

## সোর্স থেকে বিল্ড

প্রয়োজন: Rust টুলচেইন, MinGW-w64।

```console
git clone <repo> && cd Kolom
rustup target add x86_64-pc-windows-gnu
rustup target add x86_64-unknown-linux-musl   # ঐচ্ছিক: Linux ক্রস-কম্পাইল
bash scripts/make-sysroot.sh dist release
```

`dist/` ফোল্ডারে সম্পূর্ণ, বিতরণযোগ্য কলম তৈরি হবে।

```console
cargo test --workspace      # সব টেস্ট চালাও
```

## ডকুমেন্টেশন

| ডকুমেন্ট | বিষয় |
|---|---|
| [`getting-started.md`](docs/getting-started.md) | ইনস্টল, প্রথম প্রোগ্রাম, সমস্যা সমাধান |
| [`tutorial.md`](docs/tutorial.md) | ধাপে ধাপে টিউটোরিয়াল |
| [`language.md`](docs/language.md) | ভাষার স্পেসিফিকেশন |
| [`grammer.md`](docs/grammer.md) | ফরমাল গ্রামার (EBNF) |
| [`compiler.md`](docs/compiler.md) | কম্পাইলার আর্কিটেকচার |
| [`engine.md`](docs/engine.md) | UI ও গ্রাফিক্স ইঞ্জিন |
| [`roadmap.md`](docs/roadmap.md) | রোডম্যাপ |

## লাইসেন্স

[MIT](LICENSE-MIT) অথবা [Apache-2.0](LICENSE-APACHE) — যেটি আপনার সুবিধা।

**কলম দিয়ে তৈরি প্রোগ্রামের উপর কোনো লাইসেন্স-বাধ্যবাধকতা নেই** — ক্লোজড সোর্স হিসেবেও বিতরণ করতে পারবেন। বান্ডলড উপাদানের নোটিশ [`THIRD-PARTY-NOTICES.md`](THIRD-PARTY-NOTICES.md)-এ।

---

<details>
<summary><b>English summary</b></summary>

<br>

**Kolom** is a programming language written in Bengali — keywords, types, and
error messages are all in Bengali. It is not a translation layer over another
language; it was designed for Bengali speakers from the start.

```kolom
অ্যাপ {
    লেখো("হ্যালো বিশ্ব")
}
```

**Highlights**

- Compiles to native machine code via **Cranelift** — no C compiler, no
  Visual Studio, no Rust needed on the user's machine. The toolchain carries
  its own code generator and linker.
- Statically typed with inference; ownership-based memory management with no
  garbage collector.
- Native UI (windows, buttons, canvas) is part of the language.
- Also runs interpreted for fast iteration.

**Status** — The CLI still reports v1.0.0; v2.0 self-hosting is in progress,
not released. As of 2026-12-05, `cargo test --workspace --no-fail-fast`
passes 164 tests across 42 targets, including 72 interpreter golden fixtures.
Interpreter, native compiler, standard library, and UI work on Windows x64.
Linux x64 console builds and Android aarch64 cross-builds are tested; macOS
and Linux/Android native UI remain planned. See `docs/roadmap.md` §14 for
the current v2.0 status and known gaps.

**Build from source**

```console
rustup target add x86_64-pc-windows-gnu
rustup target add x86_64-unknown-linux-musl   # optional: Linux cross-compilation
bash scripts/make-sysroot.sh dist release
```

**License** — MIT OR Apache-2.0. Programs compiled with Kolom carry no
licensing obligation.

</details>

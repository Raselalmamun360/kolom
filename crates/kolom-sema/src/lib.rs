use std::collections::HashMap;

use kolom_lexer::bn_num;

use kolom_syntax::ast::*;

/// Simple Levenshtein distance for name suggestions
fn levenshtein_distance(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    
    if m == 0 { return n; }
    if n == 0 { return m; }
    
    let mut dp = vec![vec![0; n + 1]; m + 1];
    
    for i in 0..=m {
        dp[i][0] = i;
    }
    for j in 0..=n {
        dp[0][j] = j;
    }
    
    for i in 1..=m {
        for j in 1..=n {
            let cost = if a_chars[i - 1] == b_chars[j - 1] { 0 } else { 1 };
            dp[i][j] = std::cmp::min(
                std::cmp::min(dp[i - 1][j] + 1, dp[i][j - 1] + 1),
                dp[i - 1][j - 1] + cost
            );
        }
    }
    
    dp[m][n]
}

/// Find the best suggestion from a list of candidates
fn find_best_suggestion(name: &str, candidates: &[String]) -> Option<String> {
    let threshold = std::cmp::max(3, name.len() / 3);
    let mut best = None;
    let mut best_dist = threshold;
    
    for candidate in candidates {
        let dist = levenshtein_distance(name, candidate);
        if dist < best_dist {
            best_dist = dist;
            best = Some(candidate.clone());
        }
    }
    
    best
}

pub type Diagnostic = kolom_lexer::Diagnostic;

#[derive(Debug, Clone)]
pub enum StdSig {
    Const(Ty),
    Fn(Vec<Ty>, Ty),
}

pub const STDLIB_MODULES: &[&str] = &[
    "গণিত",
    "লেখা",
    "ফাইল",
    "সময়",
    "র‍্যান্ডম",
    "ফাইলসিস্টেম",
    "পাথ",
    "জেসন",
    "নেটওয়ার্ক",
    "গ্রাফিক্স",
    "ম্যাট্রিক্স",
    "জ্যামিতি",
    "পরিসংখ্যান",
    "সিস্টেম",
];

pub fn stdlib_lookup(module: &str, item: &str) -> Option<StdSig> {
    use StdSig::*;
    let d = || Ty::Dec;
    let i = || Ty::Num;
    let s = || Ty::Txt;
    let n = || Ty::Null;
    let b = || Ty::Bool;
    let sa = || Ty::Arr(Box::new(Ty::Txt));
    let da = || Ty::Arr(Box::new(Ty::Dec));
    let ma = || Ty::Arr(Box::new(Ty::Arr(Box::new(Ty::Dec))));
    Some(match (module, item) {
        ("গণিত", "পাই") => Const(d()),
        ("গণিত", "ই") => Const(d()),
        ("গণিত", "বর্গমূল") => Fn(vec![d()], d()),
        ("গণিত", "ঘনমূল") => Fn(vec![d()], d()),
        ("গণিত", "ঘাত") => Fn(vec![d(), d()], d()),
        ("গণিত", "এক্সপ") => Fn(vec![d()], d()),
        ("গণিত", "ফ্লোর") => Fn(vec![d()], i()),
        ("গণিত", "সিলিং") => Fn(vec![d()], i()),
        ("গণিত", "রাউন্ডঅফ") => Fn(vec![d()], i()),
        ("গণিত", "ট্রাংক") => Fn(vec![d()], i()),
        ("গণিত", "দশমিক_রাউন্ড") => Fn(vec![d(), i()], d()),
        ("গণিত", "সাইন") => Fn(vec![d()], d()),
        ("গণিত", "কোসাইন") => Fn(vec![d()], d()),
        ("গণিত", "ট্যান") => Fn(vec![d()], d()),
        ("গণিত", "হাইপারবোলিক_সাইন") => Fn(vec![d()], d()),
        ("গণিত", "হাইপারবোলিক_কোসাইন") => {
            Fn(vec![d()], d())
        }
        ("গণিত", "হাইপারবোলিক_ট্যান") => Fn(vec![d()], d()),
        ("গণিত", "আর্কসাইন") => Fn(vec![d()], d()),
        ("গণিত", "আর্কোকোসাইন") => Fn(vec![d()], d()),
        ("গণিত", "আর্কট্যান") => Fn(vec![d()], d()),
        ("গণিত", "আর্কট্যান২") => Fn(vec![d(), d()], d()),
        ("গণিত", "হাইপো") => Fn(vec![d(), d()], d()),
        ("গণিত", "রেডিয়ানে") => Fn(vec![d()], d()),
        ("গণিত", "ডিগ্রিতে") => Fn(vec![d()], d()),
        ("গণিত", "রৈখিক_ইন্টারপোলেশন") => {
            Fn(vec![d(), d(), d()], d())
        }
        // `লগ` is base ten, the way an unmarked "log" is read in Bangladeshi
        // schooling; the natural logarithm is spelled out. It used to be the
        // other way round, which quietly returned ln to anyone who wrote what
        // they were taught.
        ("গণিত", "লগ") => Fn(vec![d()], d()),
        ("গণিত", "লন") => Fn(vec![d()], d()),
        ("গণিত", "লগবেস") => Fn(vec![d(), d()], d()),
        ("গণিত", "গসাগু") => Fn(vec![i(), i()], i()),
        ("গণিত", "লসাগু") => Fn(vec![i(), i()], i()),
        ("গণিত", "ফ্যাক্টোরিয়াল") => Fn(vec![i()], i()),
        ("গণিত", "সমাবেশ") => Fn(vec![i(), i()], i()),
        ("গণিত", "বিন্যাস") => Fn(vec![i(), i()], i()),
        // These five take সংখ্যা or দশমিক — `check_math_overload` decides,
        // and intercepts the call before this signature is consulted. The
        // entries exist so e.g. `গণিত.সর্বনিম্ন` is still *found* when it
        // appears outside a call.
        ("গণিত", "পরম_মান") => Fn(vec![i()], i()),
        ("গণিত", "চিহ্ন") => Fn(vec![i()], i()),
        ("গণিত", "সর্বনিম্ন") => Fn(vec![i(), i()], i()),
        ("গণিত", "সর্বোচ্চ") => Fn(vec![i(), i()], i()),
        ("গণিত", "সীমাবদ্ধ") => Fn(vec![i(), i(), i()], i()),

        ("লেখা", "বড়হাতের") => Fn(vec![s()], s()),
        ("লেখা", "ছোটহাতের") => Fn(vec![s()], s()),
        ("লেখা", "ছাঁটো") => Fn(vec![s()], s()),
        ("লেখা", "স্প্লিট") => Fn(vec![s(), s()], sa()),
        ("লেখা", "জুড়াও") => Fn(vec![sa(), s()], s()),
        ("লেখা", "বদলাও") => Fn(vec![s(), s(), s()], s()),
        ("লেখা", "খুঁজো") => Fn(vec![s(), s()], i()),
        ("লেখা", "স্লাইস") => Fn(vec![s(), i(), i()], s()),
        ("লেখা", "শুরুতে_আছে") => Fn(vec![s(), s()], b()),
        ("লেখা", "শেষে_আছে") => Fn(vec![s(), s()], b()),
        ("লেখা", "ধারণ_করে") => Fn(vec![s(), s()], b()),
        ("লেখা", "পুনরাবৃত্তি") => Fn(vec![s(), i()], s()),
        ("লেখা", "উল্টানো") => Fn(vec![s()], s()),

        ("ফাইল", "পড়ো") => Fn(vec![s()], s()),
        ("ফাইল", "লেখো") => Fn(vec![s(), s()], n()),
        // আগে `যোগ` নামে ছিল — docs জুড়ে "দুই সংখ্যা যোগ করা"-র উদাহরণ
        // ফাংশনের নামও `যোগ`, তাই বিভ্রান্তিকর ছিল যোগ-করা-র সাথে কোনো
        // সম্পর্ক না থাকা সত্ত্বেও। রানটাইম সিম্বল (`kl_io_append_file`)
        // অপরিবর্তিত — শুধু এই ম্যাচ-আর্মের লিটারেল বদলেছে।
        ("ফাইল", "এপেন্ড") => Fn(vec![s(), s()], n()),
        ("ফাইল", "লাইন_তালিকা") => Fn(vec![s()], sa()),

        ("সময়", "এখন_মিলিসেকেন্ড") => Fn(vec![], i()),
        // সত্যিকারের মনোটোনিক ক্লক (`std::time::Instant`-ভিত্তিক) — process
        // শুরুর পর থেকে সেকেন্ড, epoch-সেকেন্ড নয়। বেঞ্চমার্কিং-এর জন্য: দুটো
        // রিডিং বিয়োগ করলে ঘড়ি অ্যাডজাস্টমেন্টেও কখনো উল্টো/নেগেটিভ ফল
        // আসবে না, যা `SystemTime`-ভিত্তিক হলে হতে পারত।
        ("সময়", "সেকেন্ড") => Fn(vec![], d()),
        // ক্যালেন্ডার ব্রেকডাউন — সবই UTC (টাইমজোন-নির্ভরতা এড়াতে), বর্তমান
        // মুহূর্তের। `সেকেন্ড_অংশ` ইচ্ছাকৃতভাবে `সেকেন্ড`-এর থেকে আলাদা নাম —
        // ওটা `মিনিট`-এর সেকেন্ড-অংশ, উপরের মনোটোনিক ক্লক নয়।
        ("সময়", "বছর") => Fn(vec![], i()),
        ("সময়", "মাস") => Fn(vec![], i()),
        ("সময়", "দিন") => Fn(vec![], i()),
        ("সময়", "ঘণ্টা") => Fn(vec![], i()),
        ("সময়", "মিনিট") => Fn(vec![], i()),
        ("সময়", "সেকেন্ড_অংশ") => Fn(vec![], i()),
        // ০ (রবিবার) .. ৬ (শনিবার)।
        ("সময়", "সপ্তাহের_দিন") => Fn(vec![], i()),
        ("সময়", "বর্তমান_তারিখ_লেখা") => Fn(vec![], s()),
        // উপরেরটার মতোই ফরম্যাট, কিন্তু "এখন"-এর বদলে দেওয়া
        // epoch-মিলিসেকেন্ড মুহূর্তের জন্য — যেমন
        // `ফাইলসিস্টেম.পরিবর্তনের_সময়()`-এর রিটার্ন ভ্যালু পড়ার-যোগ্য করতে।
        ("সময়", "তারিখ_লেখা") => Fn(vec![i()], s()),
        ("সময়", "ঘুমাও") => Fn(vec![i()], n()),

        ("র‍্যান্ডম", "বীজ") => Fn(vec![i()], n()),
        ("র‍্যান্ডম", "সংখ্যা") => Fn(vec![], i()),
        ("র‍্যান্ডম", "মধ্যে") => Fn(vec![i(), i()], i()),
        ("র‍্যান্ডম", "দশমিক") => Fn(vec![], d()),
        // `এলোমেলো_পছন্দ`/`এলোমেলো_মিশ্রণ` take an array of any element
        // type — `check_random_array` decides, and intercepts the call
        // before this signature is consulted. Placeholder সংখ্যা[] entries
        // exist so the names are still *found* when they appear outside a
        // call, same reasoning as `গণিত`'s overloaded entries above.
        ("র‍্যান্ডম", "এলোমেলো_পছন্দ") => {
            Fn(vec![Ty::Arr(Box::new(i()))], i())
        }
        ("র‍্যান্ডম", "এলোমেলো_মিশ্রণ") => {
            Fn(vec![Ty::Arr(Box::new(i()))], Ty::Arr(Box::new(i())))
        }

        ("ফাইলসিস্টেম", "ফাইল_আছে") => Fn(vec![s()], b()),
        ("ফাইলসিস্টেম", "ডিরেক্টরি_আছে") => {
            Fn(vec![s()], b())
        }
        ("ফাইলসিস্টেম", "ডিরেক্টরি_বানাও") => {
            Fn(vec![s()], n())
        }
        // ফাইল-শুধু (ডিরেক্টরির উপর ব্যর্থ হয়) — রিকার্সিভ ডিলিটের জন্য
        // আলাদা, স্পষ্ট নাম `ডিরেক্টরি_মুছো` (নিচে), যাতে ভুলে গোটা ট্রি
        // মুছে না যায়।
        ("ফাইলসিস্টেম", "মুছো") => Fn(vec![s()], n()),
        ("ফাইলসিস্টেম", "ডিরেক্টরি_মুছো") => {
            Fn(vec![s()], n())
        }
        ("ফাইলসিস্টেম", "তালিকা") => Fn(vec![s()], sa()),
        ("ফাইলসিস্টেম", "কপি") => Fn(vec![s(), s()], n()),
        ("ফাইলসিস্টেম", "ডিরেক্টরি_কপি") => {
            Fn(vec![s(), s()], n())
        }
        ("ফাইলসিস্টেম", "সরাও") => Fn(vec![s(), s()], n()),
        ("ফাইলসিস্টেম", "আকার") => Fn(vec![s()], i()),
        ("ফাইলসিস্টেম", "পরিবর্তনের_সময়") => {
            Fn(vec![s()], i())
        }
        ("ফাইলসিস্টেম", "বর্তমান_ডিরেক্টরি") => {
            Fn(vec![], s())
        }

        ("পাথ", "জোড়ো") => Fn(vec![s(), s()], s()),
        ("পাথ", "ফাইলনাম") => Fn(vec![s()], s()),
        ("পাথ", "ডিরেক্টরিনাম") => Fn(vec![s()], s()),
        ("পাথ", "এক্সটেনশন") => Fn(vec![s()], s()),
        ("পাথ", "পরম_পাথ") => Fn(vec![s()], s()),

        ("জেসন", "বৈধ") => Fn(vec![s()], b()),
        ("জেসন", "বের_হও") => Fn(vec![s()], s()),
        ("জেসন", "লেখা_বের_করো") => Fn(vec![s(), s()], s()),
        ("জেসন", "সংখ্যা_বের_করো") => Fn(vec![s(), s()], i()),

        ("নেটওয়ার্ক", "কানেক্ট") => Fn(vec![s(), i()], i()),
        ("নেটওয়ার্ক", "সেন্ড") => Fn(vec![i(), s()], n()),
        ("নেটওয়ার্ক", "রিসিভ") => Fn(vec![i(), i()], s()),
        ("নেটওয়ার্ক", "ক্লোজ") => Fn(vec![i()], n()),

        // NOTE: map operations are global builtins (`ম্যাপ_তৈরি`,
        // `চাবি_গুলো`, `আছে_কি`, `চাবি_মুছো`), not members of a `ম্যাপ`
        // module — `ম্যাপ` is a type keyword and is not importable.
        ("গ্রাফিক্স", "রঙ") => Fn(vec![i(), i(), i()], n()),
        ("গ্রাফিক্স", "বিন্দু") => Fn(vec![i(), i()], n()),
        ("গ্রাফিক্স", "রেখা") => Fn(vec![i(), i(), i(), i()], n()),
        ("গ্রাফিক্স", "আয়ত") => Fn(vec![i(), i(), i(), i()], n()),
        ("গ্রাফিক্স", "ভরাট_আয়ত") => {
            Fn(vec![i(), i(), i(), i()], n())
        }
        ("গ্রাফিক্স", "বৃত্ত") => Fn(vec![i(), i(), i()], n()),
        ("গ্রাফিক্স", "ভরাট_বৃত্ত") => {
            Fn(vec![i(), i(), i()], n())
        }
        ("গ্রাফিক্স", "লেখা") => Fn(vec![i(), i(), s()], n()),
        ("গ্রাফিক্স", "ফন্ট") => Fn(vec![s(), i()], n()),
        // উপবৃত্ত/আর্ক/সেক্টর — বৃত্ত/ভরাট_বৃত্তের rx==ry বিশেষ ক্ষেত্রের
        // সাধারণীকরণ (GDI-এর Ellipse()/Arc()/Pie() নিজেই bounding-box-ভিত্তিক,
        // বৃত্তে সীমাবদ্ধ নয়)। কোণ ডিগ্রিতে সংখ্যা (int), বাকি সব
        // গ্রাফিক্স ফাংশনের মতো — জ্যামিতি দশমিক/রেডিয়ান ব্যবহার করে,
        // মিশ্রিত হলে ব্যবহারকারীকে স্পষ্টভাবে রূপান্তর করতে হয়।
        ("গ্রাফিক্স", "উপবৃত্ত") => {
            Fn(vec![i(), i(), i(), i()], n())
        }
        ("গ্রাফিক্স", "ভরাট_উপবৃত্ত") => {
            Fn(vec![i(), i(), i(), i()], n())
        }
        ("গ্রাফিক্স", "আর্ক") => Fn(vec![i(), i(), i(), i(), i()], n()),
        ("গ্রাফিক্স", "সেক্টর") => {
            Fn(vec![i(), i(), i(), i(), i()], n())
        }
        ("গ্রাফিক্স", "ভরাট_সেক্টর") => {
            Fn(vec![i(), i(), i(), i(), i()], n())
        }
        // পথ/বহুভুজ/ভরাট_বহুভুজ — দশমিক[][] শুধু (জ্যামিতি.নিয়মিত_বহুভুজ/
        // উপবৃত্ত_বিন্দুর ঠিক আউটপুট আকৃতি)। সংখ্যা[][] নেয় না ইচ্ছাকৃতভাবে:
        // রানটাইম প্রতিটি বিন্দুর ভেতরের f64 বিটপ্যাটার্ন সরাসরি পড়ে, তাই
        // সংখ্যা (i64) দিলে ভুল বিট পড়ে ভুল স্থানাঙ্ক আঁকা হতো — সাইলেন্ট
        // ভুল, কম্পাইল-টাইম টাইপ ত্রুটির বদলে।
        ("গ্রাফিক্স", "পথ") => Fn(vec![ma()], n()),
        ("গ্রাফিক্স", "বহুভুজ") => Fn(vec![ma()], n()),
        ("গ্রাফিক্স", "ভরাট_বহুভুজ") => Fn(vec![ma()], n()),

        // কীবোর্ড/মাউস — প্রতি-ফ্রেম পোলিং, `টিক` হ্যান্ডলারের ভেতর থেকে
        // পড়ার জন্য বানানো (ইভেন্ট/কলব্যাক নয়)। `_আছে` = এই মুহূর্তে চাপা
        // আছে কিনা, `_হলো` = এই ফ্রেমে (গত `টিক`-এর পর থেকে) প্রথমবার চাপা
        // হয়েছে কিনা — পরের `টিক` শুরুতেই রিসেট হয়। মাউস বাটন: ০=বাম,
        // ১=ডান, ২=মাঝখান। অক্ষর/সংখ্যা কী-এর জন্য কোনো ধ্রুবক দরকার নেই —
        // তাদের ভার্চুয়াল-কী কোড তাদের বড়হাতের ASCII কোডের সমান (যেমন 'A' এর
        // জন্য ৬৫)। নিচের ধ্রুবকগুলো শুধু নন-প্রিন্টিং কী-দের জন্য, যাদের কোড
        // অনুমান করা যায় না — নামগুলো platform-independent রাখা হয়েছে
        // ইচ্ছাকৃতভাবে (আজ Win32 ভার্চুয়াল-কী কোড, কিন্তু ভবিষ্যতে অন্য কোনো
        // গ্রাফিক্স ব্যাকএন্ড এলে শুধু এই মানগুলো বদলাতে হবে, ব্যবহারকারীর
        // কোড নয়)।
        ("গ্রাফিক্স", "উপরের_তীর") => Const(i()),
        ("গ্রাফিক্স", "নিচের_তীর") => Const(i()),
        ("গ্রাফিক্স", "বামের_তীর") => Const(i()),
        ("গ্রাফিক্স", "ডানের_তীর") => Const(i()),
        ("গ্রাফিক্স", "স্পেস") => Const(i()),
        ("গ্রাফিক্স", "এন্টার") => Const(i()),
        ("গ্রাফিক্স", "এস্কেপ") => Const(i()),
        ("গ্রাফিক্স", "শিফট") => Const(i()),
        ("গ্রাফিক্স", "কন্ট্রোল") => Const(i()),
        ("গ্রাফিক্স", "ট্যাব") => Const(i()),
        ("গ্রাফিক্স", "ব্যাকস্পেস") => Const(i()),
        ("গ্রাফিক্স", "কী_চাপা_আছে") => Fn(vec![i()], b()),
        ("গ্রাফিক্স", "কী_চাপা_হলো") => Fn(vec![i()], b()),
        ("গ্রাফিক্স", "মাউস_x") => Fn(vec![], i()),
        ("গ্রাফিক্স", "মাউস_y") => Fn(vec![], i()),
        ("গ্রাফিক্স", "মাউস_চাপা_আছে") => {
            Fn(vec![i()], b())
        }
        ("গ্রাফিক্স", "মাউস_ক্লিক_হলো") => {
            Fn(vec![i()], b())
        }

        // ম্যাট্রিক্স: ভেক্টর = দশমিক[], ম্যাট্রিক্স = দশমিক[][] (row-major)।
        // সংখ্যা[]/সংখ্যা[][] নেয় না — নির্ণায়ক/বিপরীত সবসময় ভগ্নাংশ ফল দিতে
        // পারে (গণিত.বর্গমূল-এর মতো), তাই ইনপুট-টাইপ যাই হোক আউটপুট সবসময়
        // দশমিক রাখাই সহজ ও সামঞ্জস্যপূর্ণ।
        ("ম্যাট্রিক্স", "ভেক্টর_যোগ") => {
            Fn(vec![da(), da()], da())
        }
        ("ম্যাট্রিক্স", "ভেক্টর_বিয়োগ") => {
            Fn(vec![da(), da()], da())
        }
        ("ম্যাট্রিক্স", "ভেক্টর_স্কেল") => {
            Fn(vec![da(), d()], da())
        }
        ("ম্যাট্রিক্স", "ডট") => Fn(vec![da(), da()], d()),
        ("ম্যাট্রিক্স", "ক্রস") => Fn(vec![da(), da()], da()),
        ("ম্যাট্রিক্স", "নর্ম") => Fn(vec![da()], d()),

        ("ম্যাট্রিক্স", "যোগ") => Fn(vec![ma(), ma()], ma()),
        ("ম্যাট্রিক্স", "বিয়োগ") => Fn(vec![ma(), ma()], ma()),
        ("ম্যাট্রিক্স", "স্কেল") => Fn(vec![ma(), d()], ma()),
        ("ম্যাট্রিক্স", "গুণ") => Fn(vec![ma(), ma()], ma()),
        // M×v — `গুণ` (M×M) থেকে আলাদা কারণ ফলাফলের আকৃতি ভিন্ন।
        ("ম্যাট্রিক্স", "ভেক্টর_গুণ") => {
            Fn(vec![ma(), da()], da())
        }
        ("ম্যাট্রিক্স", "ট্রান্সপোজ") => {
            Fn(vec![ma()], ma())
        }
        ("ম্যাট্রিক্স", "নির্ণায়ক") => Fn(vec![ma()], d()),
        ("ম্যাট্রিক্স", "ট্রেস") => Fn(vec![ma()], d()),
        ("ম্যাট্রিক্স", "বিপরীত") => Fn(vec![ma()], ma()),
        ("ম্যাট্রিক্স", "অভেদক") => Fn(vec![i()], ma()),
        ("ম্যাট্রিক্স", "শূন্য_ম্যাট্রিক্স") => {
            Fn(vec![i(), i()], ma())
        }

        // জ্যামিতি — বিন্দু একটি ২-দৈর্ঘ্যের দশমিক[] ([x, y]), বহুভুজ একটি
        // দশমিক[][] (বিন্দুর তালিকা) — ম্যাট্রিক্সের ভেক্টর/ম্যাট্রিক্স কনভেনশন
        // অনুসরণ করে, যাতে জ্যামিতির আউটপুট সরাসরি অন্য জ্যামিতি/ম্যাট্রিক্স
        // কলে বা লুপে ব্যবহারযোগ্য হয়।
        ("জ্যামিতি", "দূরত্ব") => Fn(vec![d(), d(), d(), d()], d()),
        ("জ্যামিতি", "কোণ") => Fn(vec![d(), d(), d(), d()], d()),
        ("জ্যামিতি", "ঘোরানো") => {
            Fn(vec![d(), d(), d(), d(), d()], da())
        }
        ("জ্যামিতি", "বৃত্তের_ক্ষেত্রফল") => {
            Fn(vec![d()], d())
        }
        ("জ্যামিতি", "বৃত্তের_পরিধি") => Fn(vec![d()], d()),
        ("জ্যামিতি", "উপবৃত্তের_ক্ষেত্রফল") => {
            Fn(vec![d(), d()], d())
        }
        ("জ্যামিতি", "উপবৃত্তের_পরিধি") => {
            Fn(vec![d(), d()], d())
        }
        ("জ্যামিতি", "ত্রিভুজের_ক্ষেত্রফল") => {
            Fn(vec![d(), d(), d(), d(), d(), d()], d())
        }
        ("জ্যামিতি", "বহুভুজের_ক্ষেত্রফল") => {
            Fn(vec![ma()], d())
        }
        ("জ্যামিতি", "গোলকের_আয়তন") => Fn(vec![d()], d()),
        ("জ্যামিতি", "গোলকের_পৃষ্ঠফল") => {
            Fn(vec![d()], d())
        }
        ("জ্যামিতি", "শঙ্কুর_আয়তন") => {
            Fn(vec![d(), d()], d())
        }
        ("জ্যামিতি", "শঙ্কুর_পৃষ্ঠফল") => {
            Fn(vec![d(), d()], d())
        }
        ("জ্যামিতি", "সিলিন্ডারের_আয়তন") => {
            Fn(vec![d(), d()], d())
        }
        ("জ্যামিতি", "সিলিন্ডারের_পৃষ্ঠফল") => {
            Fn(vec![d(), d()], d())
        }
        ("জ্যামিতি", "নিয়মিত_বহুভুজ") => {
            Fn(vec![d(), d(), d(), i()], ma())
        }
        ("জ্যামিতি", "উপবৃত্ত_বিন্দু") => {
            Fn(vec![d(), d(), d(), d(), i()], ma())
        }
        ("জ্যামিতি", "রেখার_ছেদ") => {
            Fn(vec![d(), d(), d(), d(), d(), d(), d(), d()], da())
        }
        ("জ্যামিতি", "বিন্দু_বহুভুজে_আছে") => {
            Fn(vec![d(), d(), ma()], b())
        }

        // পরিসংখ্যান — সব দশমিক[] (ম্যাট্রিক্সের ভেক্টর কনভেনশন)। রৈখিক_রিগ্রেশন
        // [ঢাল, ছেদ] ফেরত দেয়, জ্যামিতি.ঘোরানোর মতো ২-উপাদানের দশমিক[]।
        ("পরিসংখ্যান", "সমষ্টি") => Fn(vec![da()], d()),
        ("পরিসংখ্যান", "গড়") => Fn(vec![da()], d()),
        ("পরিসংখ্যান", "মধ্যক") => Fn(vec![da()], d()),
        ("পরিসংখ্যান", "প্রচুরক") => Fn(vec![da()], d()),
        ("পরিসংখ্যান", "ভেদাংক") => Fn(vec![da()], d()),
        ("পরিসংখ্যান", "আদর্শ_বিচ্যুতি") => {
            Fn(vec![da()], d())
        }
        ("পরিসংখ্যান", "সহভেদাংক") => Fn(vec![da(), da()], d()),
        ("পরিসংখ্যান", "সহসম্পর্ক") => {
            Fn(vec![da(), da()], d())
        }
        ("পরিসংখ্যান", "রৈখিক_রিগ্রেশন") => {
            Fn(vec![da(), da()], da())
        }

        // সিস্টেম — কমান্ড-লাইন আর্গুমেন্ট ও এনভায়রনমেন্ট ভ্যারিয়েবল।
        // আর্গুমেন্ট() স্ক্রিপ্ট/এক্সিকিউটেবলের নিজের পাথ বাদ দিয়ে বাকিটা
        // ফেরত দেয় — ইন্টারপ্রেটেড (`কলম চালাও file.ক ...`) ও নেটিভ (compiled
        // .exe-এর নিজস্ব OS argv) দুই মোডেই।
        ("সিস্টেম", "আর্গুমেন্ট") => Fn(vec![], sa()),
        ("সিস্টেম", "পরিবেশ") => Fn(vec![s()], s()),

        _ => return None,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Ty {
    Num,
    Dec,
    Txt,
    Bool,
    Ch,
    Null,
    Arr(Box<Ty>),
    Shared(Box<Ty>),
    Map(Box<Ty>, Box<Ty>),
    Struct(String, Vec<Ty>),  // Struct name + generic type arguments (M9 enhancement)
    Enum(String, Vec<Ty>),    // Enum name + generic type arguments (M9 enhancement)
    Tuple(Vec<Ty>),
    /// A function value's type — `(param types...) -> return type`. Held by
    /// a variable/param/field typed with the `(টাইপ, ...) -> টাইপ` syntax,
    /// or synthesized for a bare reference to a declared `ফাংশন`'s name.
    Func(Vec<Ty>, Box<Ty>),
    Unknown,
    Err,
}

impl std::fmt::Display for Ty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Ty::Num => write!(f, "সংখ্যা"),
            Ty::Dec => write!(f, "দশমিক"),
            Ty::Txt => write!(f, "লেখা"),
            Ty::Bool => write!(f, "বুলিয়ান"),
            Ty::Ch => write!(f, "অক্ষর"),
            Ty::Null => write!(f, "ফাঁকা"),
            Ty::Arr(t) => write!(f, "{}[]", t),
            Ty::Shared(t) => write!(f, "শেয়ার {}", t),
            Ty::Map(k, v) => write!(f, "ম্যাম[{}, {}]", k, v),
            Ty::Struct(name, args) => {
                if args.is_empty() {
                    write!(f, "{}", name)
                } else {
                    write!(f, "{}<", name)?;
                    for (i, t) in args.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}", t)?;
                    }
                    write!(f, ">")
                }
            }
            Ty::Enum(name, args) => {
                if args.is_empty() {
                    write!(f, "{}", name)
                } else {
                    write!(f, "{}<", name)?;
                    for (i, t) in args.iter().enumerate() {
                        if i > 0 {
                            write!(f, ", ")?;
                        }
                        write!(f, "{}", t)?;
                    }
                    write!(f, ">")
                }
            }
            Ty::Tuple(items) => {
                write!(f, "(")?;
                for (i, t) in items.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", t)?;
                }
                write!(f, ")")
            }
            Ty::Func(params, ret) => {
                write!(f, "(")?;
                for (i, p) in params.iter().enumerate() {
                    if i > 0 {
                        write!(f, ", ")?;
                    }
                    write!(f, "{}", p)?;
                }
                write!(f, ") -> {}", ret)
            }
            Ty::Unknown => write!(f, "অজানা"),
            Ty::Err => write!(f, "ত্রুটি"),
        }
    }
}

fn is_move_ty(t: &Ty) -> bool {
    matches!(t, Ty::Txt | Ty::Arr(_) | Ty::Map(_, _))
}

fn poisoned(t: &Ty) -> bool {
    matches!(t, Ty::Err | Ty::Unknown)
}

/// `Ty::Unknown`/`Ty::Err` unify with anything, *including nested inside a
/// compound type* — `Arr(Unknown)` unifies with `Arr(সংখ্যা)`, not just bare
/// `Unknown` with anything. This is what makes generics work: a generic
/// তথ্য/ফাংশন's own type parameters resolve to `Ty::Unknown` wherever they
/// appear (see `resolve_type`), so e.g. `T[]` becomes `Arr(Unknown)` — a
/// call site's real argument type (`সংখ্যা[]`, `Arr(Num)`) needs to unify
/// with that structurally, not just at the top level. A strictly-conservative
/// superset of the old `a == b || poisoned(a) || poisoned(b)`: every pair
/// that unified before still does (via the `_ => a == b` fallthrough), this
/// only adds new unifying pairs, so no previously-accepted program is
/// rejected by this change.
fn unify(a: &Ty, b: &Ty) -> bool {
    if poisoned(a) || poisoned(b) {
        return true;
    }
    match (a, b) {
        (Ty::Arr(x), Ty::Arr(y)) => unify(x, y),
        (Ty::Shared(x), Ty::Shared(y)) => unify(x, y),
        (Ty::Map(k1, v1), Ty::Map(k2, v2)) => unify(k1, k2) && unify(v1, v2),
        (Ty::Func(p1, r1), Ty::Func(p2, r2)) => {
            p1.len() == p2.len() && p1.iter().zip(p2).all(|(x, y)| unify(x, y)) && unify(r1, r2)
        }
        (Ty::Tuple(xs), Ty::Tuple(ys)) => {
            xs.len() == ys.len() && xs.iter().zip(ys).all(|(x, y)| unify(x, y))
        }
        (Ty::Struct(n1, a1), Ty::Struct(n2, a2)) => {
            n1 == n2 && a1.len() == a2.len() && a1.iter().zip(a2).all(|(x, y)| unify(x, y))
        }
        (Ty::Enum(n1, a1), Ty::Enum(n2, a2)) => {
            n1 == n2 && a1.len() == a2.len() && a1.iter().zip(a2).all(|(x, y)| unify(x, y))
        }
        _ => a == b,
    }
}

#[derive(Debug, Clone)]
struct Binding {
    ty: Ty,
    is_const: bool,
    moved: bool,
    moved_by: String,
}

#[derive(Debug, Clone)]
struct FnSig {
    params: Vec<Ty>,
    ret: Ty,
    free_vars: Vec<String>, // Names of free variables (captured from enclosing scope)
}

#[derive(Debug, Default)]
pub struct Types {
    pub expr: HashMap<usize, Ty>,
    pub decl: HashMap<usize, Ty>,
    pub funcs: HashMap<String, (Vec<Ty>, Ty, Vec<String>)>, // (params, ret, free_vars)
    pub free_vars: HashMap<String, Vec<(String, Ty)>>,
}

impl Types {
    pub fn expr_of(&self, e: &Expr) -> Ty {
        self.expr
            .get(&(e as *const Expr as usize))
            .cloned()
            .unwrap_or(Ty::Unknown)
    }

    pub fn decl_of(&self, id: &Ident) -> Ty {
        self.decl
            .get(&(id as *const Ident as usize))
            .cloned()
            .unwrap_or(Ty::Unknown)
    }
}

struct Ck {
    diags: Vec<Diagnostic>,
    funcs: HashMap<String, FnSig>,
    scopes: Vec<HashMap<String, Binding>>,
    cur_ret: Option<Ty>,
    types: Types,
    imports: std::collections::HashSet<String>,
    structs: HashMap<String, Vec<(String, Ty)>>,
    /// Names of all declared `তথ্য` types, collected before any field type
    /// is resolved so a struct may reference one declared later in the file.
    struct_names: std::collections::HashSet<String>,
    /// এনাম name -> ordered (variant_name, positional payload types).
    enums: HashMap<String, Vec<(String, Vec<Ty>)>>,
    /// Names of all declared `এনাম` types, collected before any variant
    /// payload type is resolved — same forward-reference trick as
    /// `struct_names`.
    enum_names: std::collections::HashSet<String>,
    /// Variant name -> owning এনাম name. Kolom has a flat, unqualified
    /// namespace for constructor calls (`বৃত্ত(...)`, not
    /// `আকৃতি::বৃত্ত(...)`), so a variant name must be unique across every
    /// এনাম in the program — this map is also what makes that lookup O(1).
    variant_to_enum: HashMap<String, String>,
    /// তথ্য/এনাম name -> its declared `<T, ...>` arity, for checking
    /// `Name<Arg, ...>` type-position instantiations. Only generic
    /// (non-empty type-param list) types are present.
    struct_type_params: HashMap<String, usize>,
    enum_type_params: HashMap<String, usize>,
    /// While resolving a generic তথ্য/এনাম/ফাংশন's *own* declaration (fields,
    /// variant payloads, params/return), the names of its `<T, ...>` type
    /// parameters — `resolve_type` erases any of these to `Ty::Unknown`.
    /// Empty outside such a declaration.
    type_params_in_scope: std::collections::HashSet<String>,
    /// Names registered from an `এক্সটার্ন` block — otherwise indistinguishable
    /// from an ordinary ফাংশন in `self.funcs` (same signature checking), this
    /// is only consulted for diagnostics that need to say *which* kind a
    /// name is.
    extern_funcs: std::collections::HashSet<String>,
    /// Imports that name one of the user's own `.ক` files rather than a
    /// standard-library module. Their contents are merged into this program
    /// before analysis, so the module name itself is never a value — which
    /// makes `helper.foo()` an error, and this set is what lets that error
    /// say so instead of claiming the import is missing.
    user_imports: std::collections::HashSet<String>,
}

pub fn analyze(prog: &Program) -> Vec<Diagnostic> {
    analyze_typed(prog).0
}

pub fn analyze_typed(prog: &Program) -> (Vec<Diagnostic>, Types) {
    let mut ck = Ck {
        diags: Vec::new(),
        funcs: HashMap::new(),
        scopes: vec![HashMap::new()],
        cur_ret: None,
        types: Types::default(),
        imports: std::collections::HashSet::new(),
        structs: HashMap::new(),
        struct_names: std::collections::HashSet::new(),
        enums: HashMap::new(),
        enum_names: std::collections::HashSet::new(),
        variant_to_enum: HashMap::new(),
        struct_type_params: HashMap::new(),
        enum_type_params: HashMap::new(),
        type_params_in_scope: std::collections::HashSet::new(),
        extern_funcs: std::collections::HashSet::new(),
        user_imports: std::collections::HashSet::new(),
    };
    ck.check_program(prog);
    let types = std::mem::take(&mut ck.types);
    (ck.diags, types)
}

impl Ck {
    fn err(&mut self, pos: Pos, msg: impl Into<String>) {
        self.diags.push(Diagnostic {
            line: pos.line,
            col: pos.col,
            message: msg.into(),
        });
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        for s in self.scopes.iter().rev() {
            if let Some(b) = s.get(name) {
                return Some(b);
            }
        }
        None
    }

    fn lookup_mut(&mut self, name: &str) -> Option<&mut Binding> {
        for s in self.scopes.iter_mut().rev() {
            if s.contains_key(name) {
                return s.get_mut(name);
            }
        }
        None
    }

    /// Collects free variables from a function body
    /// Free variables = variables used but not declared in the function (not params or locals)
    fn collect_free_vars(
        &self,
        body: &Block,
        params: &[Param],
        prog: &Program,
    ) -> Vec<String> {
        let mut free_vars = std::collections::HashSet::new();
        let mut locals = std::collections::HashSet::new();
        let mut globals = std::collections::HashSet::new();

        self.collect_locals(&body.stmts, &mut locals);
        for f in &prog.funcs {
            globals.insert(f.name.name.clone());
        }
        for c in &prog.consts {
            globals.insert(c.name.name.clone());
        }
        for eb in &prog.externs {
            for ef in &eb.funcs {
                globals.insert(ef.name.name.clone());
            }
        }

        self.collect_free_vars_in_stmts(
            &body.stmts,
            params,
            &locals,
            &globals,
            &mut free_vars,
        );

        let mut free_vars_vec: Vec<String> = free_vars.into_iter().collect();
        free_vars_vec.sort();
        free_vars_vec
    }

    fn collect_locals(&self, stmts: &[Stmt], locals: &mut std::collections::HashSet<String>) {
        for stmt in stmts {
            match stmt {
                Stmt::Var(v) => {
                    locals.insert(v.name.name.clone());
                }
                Stmt::Const(c) => {
                    locals.insert(c.name.name.clone());
                }
                Stmt::ForEach(fe) => {
                    self.collect_pattern_names(&fe.var, locals);
                    self.collect_locals(&fe.body.stmts, locals);
                }
                Stmt::While(w) => self.collect_locals(&w.body.stmts, locals),
                Stmt::Loop(l) => self.collect_locals(&l.body.stmts, locals),
                Stmt::If(i) => {
                    self.collect_locals(&i.then.stmts, locals);
                    match &i.els {
                        Some(ElseBranch::Block(b)) => self.collect_locals(&b.stmts, locals),
                        Some(ElseBranch::If(i2)) => self.collect_locals(&i2.then.stmts, locals),
                        None => {}
                    }
                }
                Stmt::Nested(b) => self.collect_locals(&b.stmts, locals),
                Stmt::TryCatch(tc) => {
                    locals.insert(tc.err_var.name.clone());
                    self.collect_locals(&tc.body.stmts, locals);
                    self.collect_locals(&tc.handler.stmts, locals);
                }
                Stmt::Match(m) => {
                    for arm in &m.arms {
                        self.collect_pattern_names(&arm.pattern, locals);
                        self.collect_locals(&arm.body.stmts, locals);
                    }
                }
                _ => {}
            }
        }
    }

    fn collect_pattern_names(&self, pat: &Pattern, names: &mut std::collections::HashSet<String>) {
        match pat {
            Pattern::Tuple(items, _) => {
                for item in items {
                    self.collect_pattern_names(item, names);
                }
            }
            Pattern::Variant { binds, .. } => {
                for bind in binds {
                    names.insert(bind.name.clone());
                }
            }
            Pattern::Qualified { binds, .. } => {
                for bind in binds {
                    names.insert(bind.name.clone());
                }
            }
            _ => {}
        }
    }

    fn collect_free_vars_in_stmts(
        &self,
        stmts: &[Stmt],
        params: &[Param],
        locals: &std::collections::HashSet<String>,
        globals: &std::collections::HashSet<String>,
        free_vars: &mut std::collections::HashSet<String>,
    ) {
        for stmt in stmts {
            match stmt {
                Stmt::Var(v) => self.collect_free_vars_in_expr(
                    &v.init,
                    params,
                    locals,
                    globals,
                    free_vars,
                ),
                Stmt::Const(c) => self.collect_free_vars_in_expr(
                    &c.init,
                    params,
                    locals,
                    globals,
                    free_vars,
                ),
                Stmt::Expr(e) => {
                    self.collect_free_vars_in_expr(e, params, locals, globals, free_vars);
                }
                Stmt::Return(r) => {
                    if let Some(e) = &r.value {
                        self.collect_free_vars_in_expr(e, params, locals, globals, free_vars);
                    }
                }
                Stmt::If(i) => {
                    self.collect_free_vars_in_expr(&i.cond, params, locals, globals, free_vars);
                    self.collect_free_vars_in_stmts(&i.then.stmts, params, locals, globals, free_vars);
                    match &i.els {
                        Some(ElseBranch::Block(b)) => {
                            self.collect_free_vars_in_stmts(&b.stmts, params, locals, globals, free_vars)
                        }
                        Some(ElseBranch::If(i2)) => {
                            self.collect_free_vars_in_expr(&i2.cond, params, locals, globals, free_vars);
                            self.collect_free_vars_in_stmts(&i2.then.stmts, params, locals, globals, free_vars);
                        }
                        None => {}
                    }
                }
                Stmt::Loop(l) => {
                    self.collect_free_vars_in_expr(&l.count, params, locals, globals, free_vars);
                    self.collect_free_vars_in_stmts(&l.body.stmts, params, locals, globals, free_vars);
                }
                Stmt::While(w) => {
                    self.collect_free_vars_in_expr(&w.cond, params, locals, globals, free_vars);
                    self.collect_free_vars_in_stmts(&w.body.stmts, params, locals, globals, free_vars);
                }
                Stmt::ForEach(fe) => {
                    self.collect_free_vars_in_expr(&fe.iter, params, locals, globals, free_vars);
                    self.collect_free_vars_in_stmts(&fe.body.stmts, params, locals, globals, free_vars);
                }
                Stmt::Match(m) => {
                    self.collect_free_vars_in_expr(&m.scrutinee, params, locals, globals, free_vars);
                    for arm in &m.arms {
                        self.collect_free_vars_in_stmts(&arm.body.stmts, params, locals, globals, free_vars);
                    }
                }
                Stmt::Nested(b) => {
                    self.collect_free_vars_in_stmts(&b.stmts, params, locals, globals, free_vars);
                }
                Stmt::TryCatch(tc) => {
                    self.collect_free_vars_in_stmts(&tc.body.stmts, params, locals, globals, free_vars);
                    self.collect_free_vars_in_stmts(&tc.handler.stmts, params, locals, globals, free_vars);
                }
                Stmt::Widget(w) => {
                    for arg in &w.args {
                        self.collect_free_vars_in_expr(arg, params, locals, globals, free_vars);
                    }
                    if let Some(body) = &w.body {
                        self.collect_free_vars_in_stmts(&body.stmts, params, locals, globals, free_vars);
                    }
                }
                Stmt::Display(b) => {
                    self.collect_free_vars_in_stmts(&b.stmts, params, locals, globals, free_vars);
                }
                _ => {}
            }
        }
    }

    fn collect_free_vars_in_expr(
        &self,
        e: &Expr,
        params: &[Param],
        locals: &std::collections::HashSet<String>,
        globals: &std::collections::HashSet<String>,
        free_vars: &mut std::collections::HashSet<String>,
    ) {
        match &e.kind {
            ExprKind::Ident(id) => {
                let is_param = params.iter().any(|p| p.name.name == id.name);
                let is_local = locals.contains(&id.name);
                let is_global = globals.contains(&id.name);
                if !is_param && !is_local && !is_global {
                    free_vars.insert(id.name.clone());
                }
            }
            ExprKind::Unary(_, inner) => {
                self.collect_free_vars_in_expr(inner, params, locals, globals, free_vars);
            }
            ExprKind::Binary(_, l, r) => {
                self.collect_free_vars_in_expr(l, params, locals, globals, free_vars);
                self.collect_free_vars_in_expr(r, params, locals, globals, free_vars);
            }
            ExprKind::Assign(lv, rhs) => {
                self.collect_free_vars_in_lvalue(lv, params, locals, globals, free_vars);
                self.collect_free_vars_in_expr(rhs, params, locals, globals, free_vars);
            }
            ExprKind::FieldAssign(base, _, rhs) => {
                if !params.iter().any(|p| p.name.name == base.name)
                    && !locals.contains(&base.name)
                    && !globals.contains(&base.name)
                {
                    free_vars.insert(base.name.clone());
                }
                self.collect_free_vars_in_expr(rhs, params, locals, globals, free_vars);
            }
            ExprKind::Postfix(base, suffixes) => {
                self.collect_free_vars_in_expr(base, params, locals, globals, free_vars);
                for suffix in suffixes {
                    match suffix {
                        Suffix::Index(ix, _) => {
                            self.collect_free_vars_in_expr(ix, params, locals, globals, free_vars);
                        }
                        Suffix::Call(_, args, _) => {
                            for arg in args {
                                self.collect_free_vars_in_expr(arg, params, locals, globals, free_vars);
                            }
                        }
                        _ => {}
                    }
                }
            }
            ExprKind::Tuple(items) => {
                for item in items {
                    self.collect_free_vars_in_expr(item, params, locals, globals, free_vars);
                }
            }
            ExprKind::Nested(block) => {
                self.collect_free_vars_in_stmts(&block.stmts, params, locals, globals, free_vars);
            }
            ExprKind::Match(m) => {
                self.collect_free_vars_in_expr(&m.scrutinee, params, locals, globals, free_vars);
                for arm in &m.arms {
                    self.collect_free_vars_in_expr(&arm.body, params, locals, globals, free_vars);
                }
            }
            ExprKind::Lit(Lit::Array(items)) => {
                for item in items {
                    self.collect_free_vars_in_expr(item, params, locals, globals, free_vars);
                }
            }
            _ => {}
        }
    }

    fn collect_free_vars_in_lvalue(
        &self,
        lv: &LValue,
        params: &[Param],
        locals: &std::collections::HashSet<String>,
        globals: &std::collections::HashSet<String>,
        free_vars: &mut std::collections::HashSet<String>,
    ) {
        self.collect_free_vars_in_expr(&lv.base, params, locals, globals, free_vars);
    }

    /// Rejects structs/enums that contain themselves *by value*, directly or
    /// through a chain of struct fields / enum variant payloads — such a
    /// type would need infinite space. Reaching itself through a `শেয়ার`,
    /// array, or map field is fine: those are pointers, which is exactly how
    /// recursive data structures (lists, trees, ASTs) are built. Struct and
    /// enum names share this one checker because a cycle can cross between
    /// the two (a struct field of enum type whose variant holds that struct,
    /// etc).
    fn check_type_cycles(&mut self, prog: &Program) {
        for decl in &prog.structs {
            let start = &decl.name.name;
            let mut seen = std::collections::HashSet::new();
            if let Some(path) = self.value_cycle_from(start, start, &mut seen) {
                self.err(
                    decl.name.pos,
                    format!(
                        "'{}' নিজেকেই ধারণ করছে ({}) — অসীম আকার। পুনরাবৃত্ত গঠনের জন্য 'শেয়ার {}' বা '{}[]' ব্যবহার করুন",
                        start, path, start, start
                    ),
                );
            }
        }
        for decl in &prog.enums {
            let start = &decl.name.name;
            let mut seen = std::collections::HashSet::new();
            if let Some(path) = self.value_cycle_from(start, start, &mut seen) {
                self.err(
                    decl.name.pos,
                    format!(
                        "'{}' নিজেকেই ধারণ করছে ({}) — অসীম আকার। পুনরাবৃত্ত গঠনের জন্য 'শেয়ার {}' বা '{}[]' ব্যবহার করুন",
                        start, path, start, start
                    ),
                );
            }
        }
    }

    /// The inline (by-value) members of a struct or এনাম type, as
    /// (label, member_type) pairs — struct fields as-is, or synthesized
    /// `variant#index` labels for each এনাম variant's payload slots. Lets
    /// `value_cycle_from` walk either kind (and cross between them)
    /// uniformly from just the bare type name.
    fn inline_members(&self, type_name: &str) -> Option<Vec<(String, Ty)>> {
        if let Some(fields) = self.structs.get(type_name) {
            return Some(fields.clone());
        }
        if let Some(variants) = self.enums.get(type_name) {
            let mut out = Vec::new();
            for (vname, payload) in variants {
                for (i, ty) in payload.iter().enumerate() {
                    out.push((format!("{}#{}", vname, i), ty.clone()));
                }
            }
            return Some(out);
        }
        None
    }

    /// Depth-first search for a by-value path from `current` back to `start`.
    /// Returns the member path that closes the cycle, for the error message.
    fn value_cycle_from(
        &self,
        start: &str,
        current: &str,
        seen: &mut std::collections::HashSet<String>,
    ) -> Option<String> {
        if !seen.insert(current.to_string()) {
            return None;
        }
        let members = self.inline_members(current)?;
        for (mname, mty) in members {
            // Only Struct/Enum members are stored inline; Shared/Arr/Map are
            // pointers and therefore break the size recursion.
            if let Ty::Struct(next, _) | Ty::Enum(next, _) = mty {
                if next == start {
                    return Some(format!("{}.{}", current, mname));
                }
                if let Some(rest) = self.value_cycle_from(start, &next, seen) {
                    return Some(format!("{}.{} -> {}", current, mname, rest));
                }
            }
        }
        None
    }

    fn resolve_type(&mut self, te: &TypeExpr) -> Ty {
        match te {
            TypeExpr::Named(id) => {
                // A type parameter (`T` inside a generic `তথ্য`/`এনাম`/
                // `ফাংশন`'s own declaration) erases to `Ty::Unknown` —
                // Kolom's generics are type-erased, not monomorphized: the
                // declaration is checked once, opaquely, and only a call/
                // construction *site* checks concrete argument types
                // against it (see `infer_type_args`). Checked before the
                // primitive/struct/enum names below so a type parameter
                // can shadow one (unlikely in practice, but unambiguous).
                if self.type_params_in_scope.contains(&id.name) {
                    return Ty::Unknown;
                }
                match id.name.as_str() {
                    "সংখ্যা" => Ty::Num,
                    "দশমিক" => Ty::Dec,
                    "লেখা" => Ty::Txt,
                    "বুলিয়ান" => Ty::Bool,
                    "অক্ষর" => Ty::Ch,
                    "ফাঁকা" => Ty::Null,
                    other => {
                        if self.struct_names.contains(other) {
                            Ty::Struct(other.to_string(), vec![])
                        } else if self.enum_names.contains(other) {
                            Ty::Enum(other.to_string(), vec![])
                        } else {
                            self.err(
                                id.pos,
                                format!(
                                    "'{}' অজানা টাইপ — প্রিমিটিভ টাইপ ('সংখ্যা', 'লেখা', 'বুলিয়ান', ইত্যাদি) বা ঘোষিত 'তথ্য'/'এনাম' ব্যবহার করুন",
                                    other
                                ),
                            );
                            Ty::Err
                        }
                    }
                }
            }
            TypeExpr::Array(inner) => Ty::Arr(Box::new(self.resolve_type(inner))),
            TypeExpr::Shared(inner) => Ty::Shared(Box::new(self.resolve_type(inner))),
            TypeExpr::Map(k, v) => {
                let kt = self.resolve_type(k);
                if kt != Ty::Txt && kt != Ty::Num && !poisoned(&kt) {
                    self.err(
                        Pos { line: 0, col: 0 },
                        format!("ম্যাপ key হতে হবে 'লেখা' বা 'সংখ্যা', '{}' নয়", kt),
                    );
                }
                Ty::Map(Box::new(kt), Box::new(self.resolve_type(v)))
            }
            TypeExpr::Func(params, ret) => Ty::Func(
                params.iter().map(|p| self.resolve_type(p)).collect(),
                Box::new(self.resolve_type(ret)),
            ),
            // `Name<Arg, ...>` — a generic তথ্য/এনাম instantiated with
            // concrete type arguments. M9 enhancement: now tracks type arguments
            // for better diagnostics. `বাক্স<সংখ্যা>` resolves to `Ty::Struct("বাক্স", [Ty::Num])`.
            TypeExpr::Generic(id, args) => {
                let resolved_args: Vec<Ty> = args.iter().map(|a| self.resolve_type(a)).collect();
                let arity = self
                    .struct_type_params
                    .get(&id.name)
                    .or_else(|| self.enum_type_params.get(&id.name))
                    .copied();
                match arity {
                    Some(n) if n != args.len() => {
                        self.err(
                            id.pos,
                            format!(
                                "'{}' {}টি টাইপ-প্যারামিটার নেয়, {}টি দেওয়া হয়েছে",
                                id.name,
                                bn_num(n as u32),
                                bn_num(args.len() as u32)
                            ),
                        );
                    }
                    Some(_) => {}
                    None => {
                        self.err(id.pos, format!("'{}' কোনো জেনেরিক 'তথ্য'/'এনাম' নয় — টাইপ প্যারামিটার ব্যবহার করতে চাইলে '<T, ...>' দিয়ে জেনেরিক ঘোষণা করুন", id.name));
                    }
                }
                if self.struct_names.contains(&id.name) {
                    Ty::Struct(id.name.clone(), resolved_args)
                } else if self.enum_names.contains(&id.name) {
                    Ty::Enum(id.name.clone(), resolved_args)
                } else {
                    Ty::Err
                }
            }
            TypeExpr::Qualified(module, name) => {
                // Qualified type name: check if module is imported
                if !self.imports.contains(&module.name) && !self.user_imports.contains(&module.name)
                {
                    self.err(
                        module.pos,
                        format!("মডিউল '{}' ইম্পোর্ট করা হয়নি", module.name),
                    );
                    return Ty::Err;
                }
                // For now, resolve as struct/enum by full name or just the name
                if self.struct_names.contains(&name.name) {
                    Ty::Struct(name.name.clone(), vec![])
                } else if self.enum_names.contains(&name.name) {
                    Ty::Enum(name.name.clone(), vec![])
                } else {
                    self.err(
                        name.pos,
                        format!("'{}' অজানা টাইপ মডিউল '{}'-এ — মডিউলে উপলব্ধ টাইপগুলো চেক করুন বা মডিউল ইম্পোর্ট সঠিক আছে কিনা দেখুন", name.name, module.name),
                    );
                    Ty::Err
                }
            }
            TypeExpr::Tuple(items) => {
                let mut tys = Vec::new();
                for item in items {
                    tys.push(self.resolve_type(item));
                }
                Ty::Tuple(tys)
            }
        }
    }

    /// Why `module.item` could not be resolved. An import the user wrote
    /// themselves needs a different answer from one they forgot: their own
    /// module's functions are called by bare name, because its declarations
    /// are merged into this program rather than kept behind a namespace.
    fn unknown_module_msg(&self, module: &str) -> String {
        if self.user_imports.contains(module) {
            format!(
                "'{}' আপনার নিজের মডিউল — এর ফাংশন ও ধ্রুবক সরাসরি নাম দিয়ে ব্যবহার করুন, '{}.' ছাড়া",
                module, module
            )
        } else {
            format!(
                "মডিউল '{}' ইম্পোর্ট করা হয়নি — ফাইলের শুরুতে 'ইম্পোর্ট {}' দিন",
                module, module
            )
        }
    }

    fn check_program(&mut self, prog: &Program) {
        for imp in &prog.imports {
            if STDLIB_MODULES.contains(&imp.name.as_str()) {
                if !self.imports.insert(imp.name.clone()) {
                    self.err(imp.pos, format!("'{}' আগেই ইম্পোর্ট করা হয়েছে", imp.name));
                }
            } else {
                self.user_imports.insert(imp.name.clone());
            }
        }
        // Pass 1: every `তথ্য` *and* `এনাম` name, so the field/payload types
        // resolved in pass 2 may refer to a type declared later in the file
        // (and to itself, through a pointer-like `শেয়ার`/array field). Both
        // name loops must finish before either body loop starts — collecting
        // এনাম names only after struct fields were resolved would make
        // `তথ্য টোকেন { ধরন: টোকেন_ধরন }` an unknown-type error, since
        // `resolve_type` consults `enum_names`.
        for s in &prog.structs {
            self.struct_names.insert(s.name.name.clone());
            self.struct_type_params
                .insert(s.name.name.clone(), s.type_params.len());
        }
        for e in &prog.enums {
            // `resolve_type` consults `struct_names` first, so an এনাম
            // sharing a তথ্য's name would silently become unreachable as a
            // type — the তথ্য would answer to it everywhere, while the
            // এনাম's variants still constructed values of a type nothing
            // could name. Duplicate তথ্য names and duplicate এনাম names are
            // already errors; this is the same clash across the two tables.
            if self.struct_names.contains(&e.name.name) {
                self.err(
                    e.name.pos,
                    format!(
                        "'{}' নামে একটি 'তথ্য' আগেই আছে — এনামের আলাদা নাম দিন",
                        e.name.name
                    ),
                );
            }
            self.enum_names.insert(e.name.name.clone());
            self.enum_type_params
                .insert(e.name.name.clone(), e.type_params.len());
        }
        // Pass 2: resolve field types now that all names are known. A
        // generic তথ্য's own type parameters are in scope only while its
        // fields are resolved (`resolve_type` erases them to `Ty::Unknown`)
        // — see `type_params_in_scope`.
        for s in &prog.structs {
            self.type_params_in_scope = s.type_params.iter().map(|p| p.name.clone()).collect();
            let fields: Vec<(String, Ty)> = s
                .fields
                .iter()
                .map(|(n, t)| (n.name.clone(), self.resolve_type(t)))
                .collect();
            self.type_params_in_scope.clear();
            if self.structs.insert(s.name.name.clone(), fields).is_some() {
                self.err(s.name.pos, format!("দুটি তথ্যের একই নাম — '{}', অন্য নাম ব্যবহার করুন", s.name.name));
            }
        }
        // এনাম bodies — the name half of this two-pass trick ran above,
        // together with তথ্য's.
        for e in &prog.enums {
            self.type_params_in_scope = e.type_params.iter().map(|p| p.name.clone()).collect();
            let variants: Vec<(String, Vec<Ty>)> = e
                .variants
                .iter()
                .map(|(vn, payload)| {
                    (
                        vn.name.clone(),
                        payload.iter().map(|t| self.resolve_type(t)).collect(),
                    )
                })
                .collect();
            self.type_params_in_scope.clear();
            for (vname, vpos) in e.variants.iter().map(|(vn, _)| (vn.name.clone(), vn.pos)) {
                if self.struct_names.contains(&vname) {
                    self.err(
                        vpos,
                        format!("ভ্যারিয়েন্ট '{}' একটি 'তথ্য'-এর নামের সাথে সংঘর্ষ করছে", vname),
                    );
                }
                if let Some(prev_enum) = self
                    .variant_to_enum
                    .insert(vname.clone(), e.name.name.clone())
                {
                    if prev_enum != e.name.name {
                        self.err(
                            vpos,
                            format!(
                                "ভ্যারিয়েন্ট '{}' একাধিক এনামে ব্যবহৃত ('{}' ও '{}') — নাম-সংঘর্ষ",
                                vname, prev_enum, e.name.name
                            ),
                        );
                    } else {
                        self.err(vpos, format!("'{}'-এ দুটি ভ্যারিয়েন্টের একই নাম", e.name.name));
                    }
                }
            }
            if self.enums.insert(e.name.name.clone(), variants).is_some() {
                self.err(e.name.pos, format!("দুটি এনামের একই নাম — '{}', অন্য নাম ব্যবহার করুন", e.name.name));
            }
        }
        self.check_type_cycles(prog);
        for f in &prog.funcs {
            self.type_params_in_scope = f.type_params.iter().map(|p| p.name.clone()).collect();
            let sig = FnSig {
                params: f.params.iter().map(|p| self.resolve_type(&p.ty)).collect(),
                ret: self.resolve_type(&f.ret),
                free_vars: self.collect_free_vars(&f.body, &f.params, prog),
            };
            self.type_params_in_scope.clear();
            if self.funcs.insert(f.name.name.clone(), sig).is_some() {
                self.err(f.name.pos, format!("দুটি ফাংশনের একই নাম — '{}', অন্য নাম ব্যবহার করুন", f.name.name));
            }
        }
        // এক্সটার্ন ফাংশন — signature-only, no body, registered into the
        // same `self.funcs`/namespace as ordinary ফাংশন so call sites need
        // no special-casing at all (arity/type checking is identical). Not
        // generic — a type parameter on a native-linked signature has no
        // meaning here.
        for eb in &prog.externs {
            if eb.abi != "C" {
                self.err(eb.pos, format!("'{}' অজানা ABI — শুধু \"C\" সমর্থিত", eb.abi));
            }
            for ef in &eb.funcs {
                let sig = FnSig {
                    params: ef.params.iter().map(|p| self.resolve_type(&p.ty)).collect(),
                    ret: self.resolve_type(&ef.ret),
                    free_vars: vec![], // Extern functions don't capture
                };
                if self.funcs.contains_key(&ef.name.name) {
                    self.err(
                        ef.name.pos,
                        format!("'{}' নামে আগেই একটি ফাংশন ঘোষিত", ef.name.name),
                    );
                    continue;
                }
                self.extern_funcs.insert(ef.name.name.clone());
                self.funcs.insert(ef.name.name.clone(), sig);
            }
        }
        for f in &prog.funcs {
            let sig = self.funcs.get(&f.name.name).unwrap().clone();
            let entry = (sig.params.clone(), sig.ret.clone(), sig.free_vars.clone());
            self.types.funcs.insert(f.name.name.clone(), entry);
            let typed_free_vars = sig
                .free_vars
                .iter()
                .map(|name| {
                    let ty = prog
                        .consts
                        .iter()
                        .find(|c| c.name.name == *name)
                        .map(|c| self.resolve_type(&c.ty))
                        .unwrap_or(Ty::Unknown);
                    (name.clone(), ty)
                })
                .collect();
            self.types
                .free_vars
                .insert(f.name.name.clone(), typed_free_vars);
        }
        for eb in &prog.externs {
            for ef in &eb.funcs {
                if let Some(sig) = self.funcs.get(&ef.name.name) {
                    self.types
                        .funcs
                        .insert(
                            ef.name.name.clone(),
                            (sig.params.clone(), sig.ret.clone(), sig.free_vars.clone()),
                        );
                }
            }
        }
        for c in &prog.consts {
            let ty = self.resolve_type(&c.ty);
            self.types
                .decl
                .insert(&c.name as *const Ident as usize, ty.clone());
            self.scopes.last_mut().unwrap().insert(
                c.name.name.clone(),
                Binding {
                    ty,
                    is_const: true,
                    moved: false,
                    moved_by: String::new(),
                },
            );
        }
        for c in &prog.consts {
            let t = self.expr(&c.init).unwrap_or(Ty::Unknown);
            self.try_move_src(&c.init, &c.name.name);
            let ann = self
                .lookup(&c.name.name)
                .map(|b| b.ty.clone())
                .unwrap_or(Ty::Err);
            if !unify(&ann, &t) && !matches!(t, Ty::Unknown) {
                self.err(
                    c.name.pos,
                    format!(
                        "টাইপ মিসম্যাচ: '{}' ঘোষণায় '{}' চাওয়া হয়েছে, কিন্তু মানটি '{}'",
                        c.name.name, ann, t
                    ),
                );
            }
        }
        for f in &prog.funcs {
            self.check_fn(f);
        }
        match &prog.app {
            Some(app) => {
                let has_display = app.body.stmts.iter().any(|s| matches!(s, Stmt::Display(_)));
                if has_display {
                    for st in &app.body.stmts {
                        self.check_widget_outside_display(st);
                    }
                }
                self.check_block(&app.body);
            }
            None => self.err(
                Pos { line: 1, col: 1 },
                "কোনো 'অ্যাপ' ডিক্লারেশন পাওয়া যায়নি — এন্ট্রি পয়েন্ট আবশ্যক",
            ),
        }
    }

    fn check_tick(&mut self, pos: Pos, args: &[Expr]) -> Ty {
        if args.len() != 2 {
            self.err(
                pos,
                format!(
                    "'টিক' ২টি আর্গুমেন্ট নেয় — (মিলিসেকেন্ড, হ্যান্ডলার); {}টি পেয়েছে",
                    bn_num(args.len() as u32)
                ),
            );
            return Ty::Null;
        }
        let mt = self.expr(&args[0]).unwrap_or(Ty::Unknown);
        if !poisoned(&mt) && mt != Ty::Num {
            self.err(
                args[0].pos,
                format!("'টিক'-এর প্রথম আর্গুমেন্ট 'সংখ্যা' হতে হবে, পেয়েছে '{}'", mt),
            );
        }
        if let ExprKind::Ident(h) = &args[1].kind {
            match self.types.funcs.get(&h.name) {
                Some((params, _, _)) if params.is_empty() => {}
                Some((params, _, _)) => self.err(
                    args[1].pos,
                    format!(
                        "হ্যান্ডলার '{}' শূন্য-প্যারামিটার ফাংশন হতে হবে, {}টি প্যারামিটার",
                        h.name,
                        bn_num(params.len() as u32)
                    ),
                ),
                None => {
                    let candidates: Vec<String> = self.funcs.keys().cloned().collect();
                    let suggestion = find_best_suggestion(&h.name, &candidates);
                    let msg = if let Some(sugg) = suggestion {
                        format!("অজানা হ্যান্ডলার ফাংশন '{}'. আপনি কি '{}' বোঝাতে চেয়েছেন?", h.name, sugg)
                    } else {
                        format!("অজানা হ্যান্ডলার ফাংশন '{}'", h.name)
                    };
                    self.err(args[1].pos, msg);
                }
            }
        } else {
            self.err(
                args[1].pos,
                "'টিক'-এর দ্বিতীয় আর্গুমেন্ট হ্যান্ডলার ফাংশনের নাম".to_string(),
            );
        }
        Ty::Null
    }

    fn check_widget_outside_display(&mut self, s: &Stmt) {
        match s {
            Stmt::Widget(w) => self.err(
                w.pos,
                "'ডিসপ্লে' থাকলে উইজেটগুলো তার ভেতরে দাও — 'অ্যাপ'-বডিতে সরাসরি নয়".to_string(),
            ),
            Stmt::If(i) => {
                for st in &i.then.stmts {
                    self.check_widget_outside_display(st);
                }
                if let Some(e) = &i.els {
                    match e {
                        ElseBranch::Block(b) => {
                            for st in &b.stmts {
                                self.check_widget_outside_display(st);
                            }
                        }
                        ElseBranch::If(inner) => {
                            let wrapped = [Stmt::If((**inner).clone())];
                            for st in &wrapped {
                                self.check_widget_outside_display(st);
                            }
                        }
                    }
                }
            }
            Stmt::Loop(l) => {
                for st in &l.body.stmts {
                    self.check_widget_outside_display(st);
                }
            }
            Stmt::While(w2) => {
                for st in &w2.body.stmts {
                    self.check_widget_outside_display(st);
                }
            }
            Stmt::ForEach(fe) => {
                for st in &fe.body.stmts {
                    self.check_widget_outside_display(st);
                }
            }
            Stmt::Nested(b) => {
                for st in &b.stmts {
                    self.check_widget_outside_display(st);
                }
            }
            _ => {}
        }
    }

    fn check_fn(&mut self, f: &FuncDecl) {
        // A generic ফাংশন's type parameters stay in scope for its whole
        // body, not just its signature — `resolve_type` erases them to
        // `Ty::Unknown` wherever they appear (`ধরি x: T = ...` inside the
        // body included). The body is checked exactly once, opaquely, not
        // re-checked per call site — see `resolve_type`'s doc comment.
        self.type_params_in_scope = f.type_params.iter().map(|p| p.name.clone()).collect();
        self.scopes.push(HashMap::new());
        let params: Vec<(String, Ty)> = f
            .params
            .iter()
            .map(|p| (p.name.name.clone(), self.resolve_type(&p.ty)))
            .collect();
        for (name, ty) in &params {
            let dup = self.scopes.last().unwrap().contains_key(name);
            if dup {
                self.err(f.name.pos, format!("প্যারামিটার '{}' দুবার ঘোষিত", name));
                continue;
            }
            self.scopes.last_mut().unwrap().insert(
                name.clone(),
                Binding {
                    ty: ty.clone(),
                    is_const: false,
                    moved: false,
                    moved_by: String::new(),
                },
            );
            if let Some(p) = f.params.iter().find(|p| &p.name.name == name) {
                let key = &p.name as *const Ident as usize;
                self.types.decl.insert(key, ty.clone());
            }
        }
        self.cur_ret = self.funcs.get(&f.name.name).map(|s| s.ret.clone());
        for st in &f.body.stmts {
            let _ = self.check_stmt(st);
        }
        self.cur_ret = None;
        self.scopes.pop();
        self.type_params_in_scope.clear();
    }

    fn check_block(&mut self, b: &Block) {
        self.scopes.push(HashMap::new());
        for st in &b.stmts {
            let _ = self.check_stmt(st);
        }
        self.scopes.pop();
    }

    fn snapshot(&self) -> Vec<HashMap<String, Binding>> {
        self.scopes.clone()
    }

    fn restore(&mut self, snap: Vec<HashMap<String, Binding>>) {
        self.scopes = snap;
    }

    fn merge_branches(&mut self, a: &[HashMap<String, Binding>], b: &[HashMap<String, Binding>]) {
        for (ia, sa) in a.iter().enumerate() {
            if let Some(sb) = b.get(ia) {
                if let Some(live) = self.scopes.get_mut(ia) {
                    for (name, ba) in sa.iter() {
                        if let Some(bb) = sb.get(name) {
                            if let Some(lb) = live.get_mut(name) {
                                lb.moved = ba.moved || bb.moved;
                                if lb.moved {
                                    lb.moved_by = if ba.moved {
                                        ba.moved_by.clone()
                                    } else {
                                        bb.moved_by.clone()
                                    };
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    fn define_var(&mut self, name: &Ident, ty: Ty, is_const: bool) {
        let scope = self.scopes.last_mut().unwrap();
        if scope.contains_key(&name.name) {
            self.err(name.pos, format!("'{}' এই স্কোপে আগেই ঘোষিত", name.name));
            return;
        }
        scope.insert(
            name.name.clone(),
            Binding {
                ty,
                is_const,
                moved: false,
                moved_by: String::new(),
            },
        );
    }

    fn try_move_src(&mut self, src: &Expr, dest: &str) {
        if let ExprKind::Ident(id) = &src.kind {
            let is_mv = self
                .lookup(&id.name)
                .map(|b| is_move_ty(&b.ty))
                .unwrap_or(false);
            if is_mv {
                if let Some(b) = self.lookup_mut(&id.name) {
                    b.moved = true;
                    b.moved_by = dest.to_string();
                }
            }
        }
    }

    fn check_stmt(&mut self, s: &Stmt) -> Ty {
        match s {
            Stmt::Var(v) => {
                // `None` here means "no type to infer at all" — only an empty
                // array literal produces it. `Some(Ty::Unknown)` is different:
                // the type is real but erased (a generic payload), and the
                // read is deferred to the interpreter, so it needs no
                // annotation. Keep the two apart before flattening.
                let inferable = self.expr(&v.init);
                let t = inferable.clone().unwrap_or(Ty::Unknown);
                self.try_move_src(&v.init, &v.name.name);
                let final_ty = match &v.ty {
                    Some(te) => {
                        let ann = self.resolve_type(te);
                        if !unify(&ann, &t) && !matches!(t, Ty::Unknown) {
                            self.err(
                                v.name.pos,
                                format!(
                                    "টাইপ মিসম্যাচ: '{}' ঘোষণায় '{}' চাওয়া হয়েছে, কিন্তু মানটি '{}'",
                                    v.name.name, ann, t
                                ),
                            );
                        }
                        ann
                    }
                    None => {
                        if inferable.is_none() {
                            self.err(
                                v.name.pos,
                                "খালি অ্যারের টাইপ অনুমান করা যায় না — ঘোষণায় ': টাইপ[]' দিন".to_string(),
                            );
                            return Ty::Err;
                        } else {
                            t
                        }
                    }
                };
                self.define_var(&v.name, final_ty.clone(), false);
                self.types
                    .decl
                    .insert(&v.name as *const Ident as usize, final_ty);
                Ty::Null
            }
            Stmt::Const(c) => {
                let t = self.expr(&c.init).unwrap_or(Ty::Unknown);
                self.try_move_src(&c.init, &c.name.name);
                let ann = self.resolve_type(&c.ty);
                if !unify(&ann, &t) && !matches!(t, Ty::Unknown) {
                    self.err(
                        c.name.pos,
                        format!(
                            "টাইপ মিসম্যাচ: '{}' ঘোষণায় '{}' চাওয়া হয়েছে, কিন্তু মানটি '{}'",
                            c.name.name, ann, t
                        ),
                    );
                }
                self.define_var(&c.name, ann.clone(), true);
                self.types
                    .decl
                    .insert(&c.name as *const Ident as usize, ann);
                Ty::Null
            }
            Stmt::If(i) => {
                let ct = self.expr(&i.cond).unwrap_or(Ty::Unknown);
                if !poisoned(&ct) && ct != Ty::Bool {
                    self.err(
                        i.pos,
                        format!("'যদি'-এর শর্ত 'বুলিয়ান' টাইপের হতে হবে, পেয়েছে '{}'", ct),
                    );
                }
                let pre = self.snapshot();
                self.check_block(&i.then);
                let after_then = self.snapshot();
                self.restore(pre.clone());
                if let Some(els) = &i.els {
                    match els {
                        ElseBranch::Block(b) => self.check_block(b),
                        ElseBranch::If(inner) => {
                            let _ = self.check_stmt(&Stmt::If((**inner).clone()));
                        }
                    }
                }
                let after_else = self.snapshot();
                self.restore(pre);
                self.merge_branches(&after_then, &after_else);
                Ty::Null
            }
            Stmt::Loop(l) => {
                let ct = self.expr(&l.count).unwrap_or(Ty::Unknown);
                if !poisoned(&ct) && ct != Ty::Num {
                    self.err(
                        l.pos,
                        format!("'লুপ'-এর সংখ্যা 'সংখ্যা' টাইপের হতে হবে, পেয়েছে '{}'", ct),
                    );
                }
                self.check_block(&l.body);
                Ty::Null
            }
            Stmt::While(w) => {
                let ct = self.expr(&w.cond).unwrap_or(Ty::Unknown);
                if !poisoned(&ct) && ct != Ty::Bool {
                    self.err(
                        w.pos,
                        format!("'যতক্ষণ'-এর শর্ত 'বুলিয়ান' টাইপের হতে হবে, পেয়েছে '{}'", ct),
                    );
                }
                self.check_block(&w.body);
                Ty::Null
            }
            Stmt::ForEach(fe) => {
                let it = self.expr(&fe.iter).unwrap_or(Ty::Unknown);
                let elem = match it {
                    Ty::Arr(t) => *t,
                    Ty::Unknown | Ty::Err => Ty::Unknown,
                    other => {
                        self.err(
                            fe.pos,
                            format!("'প্রতি'-তে অ্যারে প্রত্যাশিত, পেয়েছে '{}'", other),
                        );
                        Ty::Err
                    }
                };
                // Support simple ident, wildcard, and tuple patterns in for-each
                match &fe.var {
                    Pattern::Wildcard(_) => {
                        // Don't bind anything
                    }
                    Pattern::Variant { name, binds, pos } if binds.is_empty() => {
                        // Simple identifier pattern
                        self.types
                            .decl
                            .insert(name as *const Ident as usize, elem.clone());
                        let mut sc = HashMap::new();
                        sc.insert(
                            name.name.clone(),
                            Binding {
                                ty: elem,
                                is_const: false,
                                moved: false,
                                moved_by: String::new(),
                            },
                        );
                        self.scopes.push(sc);
                    }
                    Pattern::Tuple(patterns, pat_pos) => {
                        // Tuple pattern: each element should match the tuple element type
                        if let Ty::Tuple(elem_tys) = &elem {
                            let mut sc = HashMap::new();
                            for (pat, elem_ty) in patterns.iter().zip(elem_tys.iter()) {
                                match pat {
                                    Pattern::Wildcard(_) => {}
                                    Pattern::Variant { name, binds, .. } if binds.is_empty() => {
                                        self.types
                                            .decl
                                            .insert(name as *const Ident as usize, elem_ty.clone());
                                        sc.insert(
                                            name.name.clone(),
                                            Binding {
                                                ty: elem_ty.clone(),
                                                is_const: false,
                                                moved: false,
                                                moved_by: String::new(),
                                            },
                                        );
                                    }
                                    _ => {
                                        self.err(
                                            *pat_pos,
                                            "টাপল প্যাটার্নে শুধু সাধারণ প্যাটার্ন সমর্থিত".to_string(),
                                        );
                                    }
                                }
                            }
                            self.scopes.push(sc);
                        } else {
                            // Unknown or non-tuple element type
                            let mut sc = HashMap::new();
                            for pat in patterns {
                                match pat {
                                    Pattern::Wildcard(_) => {}
                                    Pattern::Variant { name, binds, .. } if binds.is_empty() => {
                                        sc.insert(
                                            name.name.clone(),
                                            Binding {
                                                ty: Ty::Unknown,
                                                is_const: false,
                                                moved: false,
                                                moved_by: String::new(),
                                            },
                                        );
                                    }
                                    _ => {}
                                }
                            }
                            self.scopes.push(sc);
                        }
                    }
                    _ => {
                        // Other patterns - not yet supported
                        self.err(fe.pos, "টাপল প্যাটার্ন 'প্রতি'-তে এখনো সমর্থিত নয়".to_string());
                        let mut sc = HashMap::new();
                        self.scopes.push(sc);
                    }
                }
                for st in &fe.body.stmts {
                    let _ = self.check_stmt(st);
                }
                self.scopes.pop();
                Ty::Null
            }
            Stmt::Return(r) => {
                let expected = self.cur_ret.clone().unwrap_or(Ty::Null);
                match &r.value {
                    Some(e) => {
                        let t = self.expr(e).unwrap_or(Ty::Unknown);
                        self.try_move_src(e, "রিটার্ন");
                        if !unify(&expected, &t) {
                            self.err(
                                r.pos,
                                format!(
                                    "'রিটার্ন' টাইপ অমিল — '{}' প্রত্যাশিত, '{}' পাওয়া গেছে",
                                    expected, t
                                ),
                            );
                        }
                    }
                    None => {
                        if expected != Ty::Null && !poisoned(&expected) {
                            self.err(
                                r.pos,
                                format!(
                                    "এই ফাংশন '{}' ফেরত দেওয়ার কথা — 'রিটার্ন'-এর পরে মান দিন",
                                    expected
                                ),
                            );
                        }
                    }
                }
                Ty::Null
            }
            Stmt::Break(_) | Stmt::Continue(_) => Ty::Null,
            Stmt::Expr(e) => self.expr(e).unwrap_or(Ty::Unknown),
            Stmt::Nested(b) => {
                self.check_block(b);
                Ty::Null
            }
            Stmt::Widget(w) => {
                match w.kw.as_str() {
                    "ইনপুট" => {
                        if !w.args.is_empty() {
                            self.err(w.pos, "'ইনপুট' কোনো আর্গুমেন্ট নেয় না".to_string());
                        }
                    }
                    "টেক্সট" => {
                        if w.args.len() != 1 {
                            self.err(
                                w.pos,
                                format!(
                                    "'টেক্সট' ঠিক ১টি 'লেখা' আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                                    bn_num(w.args.len() as u32)
                                ),
                            );
                        } else {
                            let t = self.expr(&w.args[0]).unwrap_or(Ty::Unknown);
                            if !poisoned(&t) && t != Ty::Txt {
                                self.err(
                                    w.args[0].pos,
                                    format!("'টেক্সট'-এর আর্গুমেন্ট 'লেখা' হতে হবে, পেয়েছে '{}'", t),
                                );
                            }
                        }
                    }
                    "বাটন" => {
                        if w.args.is_empty() || w.args.len() > 2 {
                            self.err(
                                w.pos,
                                format!(
                                    "'বাটন' ১টি 'লেখা' ও (ঐচ্ছিক) ১টি হ্যান্ডলার নেয়, {}টি পেয়েছে",
                                    bn_num(w.args.len() as u32)
                                ),
                            );
                        } else {
                            let t = self.expr(&w.args[0]).unwrap_or(Ty::Unknown);
                            if !poisoned(&t) && t != Ty::Txt {
                                self.err(
                                    w.args[0].pos,
                                    format!("'বাটন'-এর লেবেল 'লেখা' হতে হবে, পেয়েছে '{}'", t),
                                );
                            }
                            if w.args.len() == 2 {
                                if let ExprKind::Ident(h) = &w.args[1].kind {
                                    match self.types.funcs.get(&h.name) {
                                        Some((params, _, _)) if params.is_empty() => {}
                                        Some((params, _, _)) => self.err(
                                            w.args[1].pos,
                                            format!(
                                                "হ্যান্ডলার '{}' শূন্য-প্যারামিটার ফাংশন হতে হবে, {}টি প্যারামিটার",
                                                h.name,
                                                bn_num(params.len() as u32)
                                            ),
                                        ),
                                        None => {
                                            let candidates: Vec<String> = self.funcs.keys().cloned().collect();
                                            let suggestion = find_best_suggestion(&h.name, &candidates);
                                            let msg = if let Some(sugg) = suggestion {
                                                format!("অজানা হ্যান্ডলার ফাংশন '{}'. আপনি কি '{}' বোঝাতে চেয়েছেন?", h.name, sugg)
                                            } else {
                                                format!("অজানা হ্যান্ডলার ফাংশন '{}'", h.name)
                                            };
                                            self.err(w.args[1].pos, msg);
                                        }
                                    }
                                } else {
                                    self.err(
                                        w.args[1].pos,
                                        "'বাটন'-এর দ্বিতীয় আর্গুমেন্ট হ্যান্ডলার ফাংশনের নাম".to_string(),
                                    );
                                }
                            }
                        }
                    }
                    "ক্যানভাস" => {
                        if w.args.len() != 2 {
                            self.err(
                                w.pos,
                                format!(
                                    "'ক্যানভাস' ২টি 'সংখ্যা' আর্গুমেন্ট নেয় (প্রস্থ, উচ্চতা), {}টি পেয়েছে",
                                    bn_num(w.args.len() as u32)
                                ),
                            );
                        } else {
                            for (i, a) in w.args.iter().enumerate() {
                                let t = self.expr(a).unwrap_or(Ty::Unknown);
                                if !poisoned(&t) && t != Ty::Num {
                                    self.err(
                                        a.pos,
                                        format!(
                                            "'ক্যানভাস'-এর আর্গুমেন্ট #{} 'সংখ্যা' হতে হবে, পেয়েছে '{}'",
                                            bn_num((i + 1) as u32),
                                            t
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    "ছবি" => {
                        if w.args.len() != 1 {
                            self.err(
                                w.pos,
                                format!(
                                    "'ছবি' ঠিক ১টি 'লেখা' আর্গুমেন্ট (ফাইলপথ) নেয়, {}টি পেয়েছে",
                                    bn_num(w.args.len() as u32)
                                ),
                            );
                        } else {
                            let t = self.expr(&w.args[0]).unwrap_or(Ty::Unknown);
                            if !poisoned(&t) && t != Ty::Txt {
                                self.err(
                                    w.args[0].pos,
                                    format!("'ছবি'-এর আর্গুমেন্ট 'লেখা' হতে হবে, পেয়েছে '{}'", t),
                                );
                            }
                        }
                    }
                    _ => {
                        for a in &w.args {
                            let _ = self.expr(a);
                        }
                    }
                }
                if let Some(b) = &w.body {
                    self.check_block(b);
                }
                Ty::Null
            }
            Stmt::TryCatch(tc) => {
                self.check_block(&tc.body);
                self.scopes.push(HashMap::new());
                self.scopes.last_mut().unwrap().insert(
                    tc.err_var.name.clone(),
                    Binding {
                        ty: Ty::Txt,
                        is_const: false,
                        moved: false,
                        moved_by: String::new(),
                    },
                );
                self.check_block(&tc.handler);
                self.scopes.pop();
                Ty::Null
            }
            Stmt::Display(_) => Ty::Null,
            Stmt::Match(m) => {
                let scrutinee_ty = self.expr(&m.scrutinee).unwrap_or(Ty::Unknown);
                let (enum_name, variants) = match &scrutinee_ty {
                    Ty::Enum(name, _) => (
                        Some(name.clone()),
                        self.enums.get(name).cloned().unwrap_or_default(),
                    ),
                    Ty::Unknown | Ty::Err => (None, Vec::new()),
                    _ => (None, Vec::new()),
                };
                let mut covered = std::collections::HashSet::new();
                let mut has_wildcard = false;
                for arm in &m.arms {
                    let pre = self.snapshot();
                    self.scopes.push(HashMap::new());
                    match &arm.pattern {
                        Pattern::Wildcard(pos) => {
                            if has_wildcard {
                                self.err(*pos, "'_'-এর পর আরেকটি '_' শাখা অপ্রয়োজনীয়".to_string());
                            }
                            has_wildcard = true;
                        }
                        Pattern::Variant { name, binds, pos } => {
                            if !covered.insert(name.name.clone()) {
                                self.err(*pos, format!("'{}' প্যাটার্ন একাধিকবার", name.name));
                            }
                            if let Some((_, payload)) = variants.iter().find(|(v, _)| v == &name.name) {
                                if payload.len() != binds.len() {
                                    self.err(*pos, format!("'{}' প্যাটার্নে {}টি বাইন্ডিং দরকার, {}টি দেওয়া হয়েছে", name.name, payload.len(), binds.len()));
                                }
                                for (bind, ty) in binds.iter().zip(payload.iter()) {
                                    self.define_var(bind, ty.clone(), false);
                                }
                            } else if enum_name.is_some() {
                                self.err(*pos, format!("'{}' নামে কোনো ভ্যারিয়েন্ট নেই", name.name));
                            }
                        }
                        Pattern::Qualified { variant, binds, pos, .. } => {
                            if let Some((_, payload)) = variants.iter().find(|(v, _)| v == &variant.name) {
                                for (bind, ty) in binds.iter().zip(payload.iter()) {
                                    self.define_var(bind, ty.clone(), false);
                                }
                            } else if enum_name.is_some() {
                                self.err(*pos, format!("'{}' নামে কোনো ভ্যারিয়েন্ট নেই", variant.name));
                            }
                        }
                        Pattern::Tuple(items, _) => {
                            for item in items {
                                if let Pattern::Wildcard(_) = item {
                                    continue;
                                }
                            }
                        }
                        Pattern::Literal(_, _) => {}
                    }
                    for stmt in &arm.body.stmts {
                        let _ = self.check_stmt(stmt);
                    }
                    self.scopes.pop();
                    self.restore(pre);
                }
                if let Some(name) = enum_name {
                    if !has_wildcard {
                        let enum_variants = self.enums.get(&name).cloned().unwrap_or_default();
                        if enum_variants.iter().any(|(v, _)| !covered.contains(v)) {
                            self.err(m.pos, "'মিলাও'-এর এনাম ভ্যারিয়েন্ট সব শাখায় কভার করা হয়নি".to_string());
                        }
                    }
                }
                Ty::Null
            }
        }
    }

    fn expr(&mut self, e: &Expr) -> Option<Ty> {
        let t = self.expr_inner(e);
        let key = e as *const Expr as usize;
        let recorded = t.clone().unwrap_or(Ty::Unknown);
        self.types.expr.insert(key, recorded);
        t
    }

    fn expr_inner(&mut self, e: &Expr) -> Option<Ty> {
        Some(match &e.kind {
            ExprKind::Lit(l) => match l {
                Lit::Int(_) => Ty::Num,
                Lit::Float(_) => Ty::Dec,
                Lit::Str(_) => Ty::Txt,
                Lit::Char(_) => Ty::Ch,
                Lit::Bool(_) => Ty::Bool,
                Lit::Null => Ty::Null,
                Lit::Array(items) => {
                    if items.is_empty() {
                        return None;
                    }
                    let mut elem: Option<Ty> = None;
                    for it in items {
                        let t = self.expr(it).unwrap_or(Ty::Unknown);
                        match &elem {
                            None => elem = Some(t),
                            Some(prev) => {
                                if !unify(prev, &t) {
                                    self.err(
                                        it.pos,
                                        format!(
                                            "অ্যারের সব এলিমেন্ট একই টাইপের হতে হবে — '{}' প্রত্যাশিত, '{}' পাওয়া গেছে",
                                            prev, t
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    Ty::Arr(Box::new(elem.unwrap_or(Ty::Err)))
                }
            },
            ExprKind::Ident(id) => {
                if matches!(
                    id.name.as_str(),
                    "লেখো"
                        | "দৈর্ঘ্য"
                        | "কপি"
                        | "শেয়ার_করো"
                        | "মান"
                        | "বসাও"
                        | "লেখায়"
                        | "সাজাও"
                        | "যোগ_করো"
                        | "সংখ্যায়"
                        | "দশমিকে"
                        | "কোডে"
                        | "অক্ষরে"
                        | "ম্যাপ_তৈরি"
                        | "চাবি_গুলো"
                        | "আছে_কি"
                        | "চাবি_মুছো"
                        | "পড়ো_লাইন"
                ) {
                    return Some(Ty::Unknown);
                }
                // A তথ্য or এনাম-variant *name* is not a value — only a
                // call to it is (`ব্যক্তি("রহিম")`, `লাল()`), and a call
                // parses as `ExprKind::Postfix`, never reaching this arm.
                // Reaching it means the constructor call was written
                // without its parentheses, which used to type as `Unknown`
                // and fail only when that line ran — the exact shape of bug
                // এনাম exists to rule out.
                if self.structs.contains_key(&id.name) {
                    self.err(
                        id.pos,
                        format!("'{}' একটি 'তথ্য' — মান বানাতে '{}(...)' লিখুন", id.name, id.name),
                    );
                    return Some(Ty::Err);
                }
                if self.variant_to_enum.contains_key(&id.name) {
                    self.err(
                        id.pos,
                        format!(
                            "'{}' একটি এনাম ভ্যারিয়েন্ট — মান বানাতে '{}()' লিখুন",
                            id.name, id.name
                        ),
                    );
                    return Some(Ty::Err);
                }
                // A local binding always shadows a same-named top-level
                // `ফাংশন`: indirect calls already follow that rule (see the
                // `ExprKind::Postfix` arm below), and bare references have to
                // agree. Otherwise `ধরি শুরু = ৩` inside a scan function that
                // also declares `ফাংশন শুরু(...)` typed as the *function*, so
                // passing `শুরু` to `লেখা.স্লাইস` was rejected as a
                // four-parameter function — a real bug the M4 self-hosted
                // dumper hit (`selfhost/compiler/লেক্সার.ক`'s `শুরু` local).
                let info = match self.lookup(&id.name) {
                    None => None,
                    Some(b) => Some((b.ty.clone(), b.moved, b.moved_by.clone())),
                };
                // With no local of that name, a bare reference to a declared
                // `ফাংশন`'s name (not immediately called — a direct call
                // `বর্গ(৫)` parses as `ExprKind::Postfix`, never reaching this
                // arm) is a first-class function value.
                if info.is_none() {
                    if let Some(sig) = self.funcs.get(&id.name) {
                        return Some(Ty::Func(sig.params.clone(), Box::new(sig.ret.clone())));
                    }
                }
                match info {
                    None => {
                        self.err(id.pos, format!("অঘোষিত ভ্যারিয়েবল '{}'", id.name));
                        Ty::Err
                    }
                    Some((ty, moved, moved_by)) => {
                        if moved {
                            self.err(
                                id.pos,
                                format!(
                                    "'{}' ইতিমধ্যে '{}'-তে মুভ হয়ে গেছে। মুভ হওয়ার পর '{}' ব্যবহার করা যাবে না।",
                                    id.name, moved_by, id.name
                                ),
                            );
                        }
                        ty
                    }
                }
            }
            ExprKind::Qualified { module, name } => {
                // `ক.খ` is a module item only when `ক` is not a local
                // variable. A local always wins — whatever its type, this is
                // a field read, and falling through to the module lookup
                // below would blame a missing `ইম্পোর্ট ক` for it.
                if let Some(b) = self.lookup(&module.name) {
                    let bt = b.ty.clone();
                    match &bt {
                        Ty::Struct(sname, _) => {
                            if let Some(fields) = self.structs.get(sname) {
                                match fields.iter().find(|(n, _)| n == &name.name) {
                                    Some((_, ft)) => return Some(ft.clone()),
                                    None => {
                                        self.err(
                                            name.pos,
                                            format!("'{}' তথ্যে ফিল্ড '{}' নেই", sname, name.name),
                                        );
                                        return Some(Ty::Err);
                                    }
                                }
                            }
                            return Some(Ty::Err);
                        }
                        // A generic এনাম's payload binding erases to
                        // `Unknown` — `মিলাও o { কিছু(v) => v.শুরু }` with
                        // `o: বিকল্প<টোকেন>` cannot name `v`'s type here,
                        // because `Ty::Enum` carries no type arguments (see
                        // `resolve_type`: generics are erased, not
                        // monomorphized). Defer the field read to the
                        // interpreter rather than reject it.
                        Ty::Unknown | Ty::Err => return Some(Ty::Unknown),
                        other => {
                            self.err(
                                name.pos,
                                format!("'{}' টাইপের উপর ফিল্ড অ্যাক্সেস করা যায় না", other),
                            );
                            return Some(Ty::Err);
                        }
                    }
                }
                if !self.imports.contains(&module.name) {
                    let msg = self.unknown_module_msg(&module.name);
                    self.err(module.pos, msg);
                    return None;
                }
                match stdlib_lookup(&module.name, &name.name) {
                    None => {
                        self.err(
                            name.pos,
                            format!("মডিউল '{}'-এ '{}' নেই", module.name, name.name),
                        );
                        Ty::Err
                    }
                    Some(StdSig::Const(t)) => t,
                    Some(StdSig::Fn(_, _)) => {
                        self.err(
                            name.pos,
                            format!(
                                "'{}.{}' একটি ফাংশন — কল করে ব্যবহার করুন",
                                module.name, name.name
                            ),
                        );
                        Ty::Err
                    }
                }
            }
            ExprKind::FieldAssign(base, field, rhs) => {
                let rt = self.expr(rhs).unwrap_or(Ty::Unknown);
                let bt = match self.lookup(&base.name) {
                    Some(b) => b.ty.clone(),
                    None => {
                        self.err(base.pos, format!("অঘোষিত ভ্যারিয়েবল '{}'", base.name));
                        return Some(Ty::Null);
                    }
                };
                if let Ty::Struct(sname, _) = &bt {
                    if let Some(fields) = self.structs.get(sname) {
                        if let Some((_, fty)) = fields.iter().find(|(n, _)| n == &field.name) {
                            if !unify(fty, &rt) {
                                self.err(
                                    field.pos,
                                    format!(
                                        "ফিল্ড '{}' টাইপ অমিল — '{}' প্রত্যাশিত, '{}' পাওয়া গেছে",
                                        field.name, fty, rt
                                    ),
                                );
                            }
                        } else {
                            self.err(
                                field.pos,
                                format!("'{}' তথ্যে ফিল্ড '{}' নেই", sname, field.name),
                            );
                        }
                    }
                } else {
                    self.err(base.pos, format!("'{}' তথ্য নয়", base.name));
                }
                Ty::Null
            }
            ExprKind::Unary(op, inner) => {
                let t = self.expr(inner).unwrap_or(Ty::Unknown);
                match op {
                    UnaryOp::Neg => {
                        if poisoned(&t) {
                            Ty::Unknown
                        } else if t == Ty::Num || t == Ty::Dec {
                            t
                        } else {
                            self.err(e.pos, "ইউনারি '-'-এর অপারেন্ড সংখ্যা হতে হবে");
                            Ty::Err
                        }
                    }
                    UnaryOp::Not => {
                        if poisoned(&t) {
                            Ty::Unknown
                        } else if t == Ty::Bool {
                            Ty::Bool
                        } else {
                            self.err(e.pos, "'না'-এর অপারেন্ড 'বুলিয়ান' হতে হবে");
                            Ty::Err
                        }
                    }
                }
            }
            ExprKind::Binary(op, l, r) => {
                let lt = self.expr(l).unwrap_or(Ty::Unknown);
                let rt = self.expr(r).unwrap_or(Ty::Unknown);
                self.binary(*op, lt, rt, e.pos)
            }
            ExprKind::Assign(target, rhs) => {
                let rt = self.expr(rhs).unwrap_or(Ty::Unknown);
                self.check_assign(target, rhs, rt);
                Ty::Null
            }
            ExprKind::Postfix(base, sfx) => {
                let mut callable: Option<String> = match &base.kind {
                    ExprKind::Ident(id) => Some(id.name.clone()),
                    ExprKind::Qualified { module, name } => {
                        // `a.b` is a module item only when `a` is not a local
                        // variable; otherwise it is a field read that more
                        // suffixes may chain onto (`ব.ভি.মান`) — including
                        // when `a`'s type is erased to `Unknown` by generics.
                        if self.lookup(&module.name).is_some() {
                            None
                        } else {
                            // `self.imports` only ever tracks *stdlib*
                            // modules (see `check_program`) — a package
                            // import lands in `user_imports` alongside plain
                            // sibling files, with no set distinguishing the
                            // two here. Infer "this is a real package" the
                            // same way `call_stdlib`'s fallback does: it has
                            // *some* mangled `"module::_"` function merged
                            // in. Skip the "unknown module" warning for that
                            // case — `call_stdlib` will resolve (or report a
                            // precise per-item error for) the call itself.
                            let prefix = format!("{}::", module.name);
                            let is_package = self.funcs.keys().any(|k| k.starts_with(&prefix));
                            if !self.imports.contains(&module.name) && !is_package {
                                let msg = self.unknown_module_msg(&module.name);
                                self.err(module.pos, msg);
                            }
                            Some(format!("{}::{}", module.name, name.name))
                        }
                    }
                    _ => None,
                };
                let mut cur = match &base.kind {
                    ExprKind::Ident(id) => {
                        let info = self
                            .lookup(&id.name)
                            .map(|b| (b.ty.clone(), b.moved, b.moved_by.clone()));
                        match info {
                            None => {
                                if !matches!(
                                    id.name.as_str(),
                                    "লেখো"
                                        | "দৈর্ঘ্য"
                                        | "কপি"
                                        | "শেয়ার_করো"
                                        | "মান"
                                        | "বসাও"
                                        | "লেখায়"
                                        | "সাজাও"
                                        | "যোগ_করো"
                                        | "সংখ্যায়"
                                        | "কোডে"
                                        | "অক্ষরে"
                                        | "দশমিকে"
                                        | "ম্যাপ_তৈরি"
                                        | "চাবি_গুলো"
                                        | "আছে_কি"
                                        | "চাবি_মুছো"
                                        | "পড়ো_লাইন"
                                ) && !self.funcs.contains_key(&id.name)
                                    && !self.structs.contains_key(&id.name)
                                    && !self.variant_to_enum.contains_key(&id.name)
                                {
                                    self.err(id.pos, format!("অঘোষিত ভ্যারিয়েবল '{}'", id.name));
                                }
                                Ty::Unknown
                            }
                            Some((ty, moved, moved_by)) => {
                                if moved {
                                    self.err(
                                        id.pos,
                                        format!(
                                            "'{}' ইতিমধ্যে '{}'-তে মুভ হয়ে গেছে। মুভ হওয়ার পর '{}' ব্যবহার করা যাবে না।",
                                            id.name, moved_by, id.name
                                        ),
                                    );
                                }
                                ty
                            }
                        }
                    }
                    // Mirrors the bare-`ExprKind::Qualified` case above
                    // (`ব.ম` with no further suffix) — without this, a chain
                    // like `ব.ম[কী]` or `ব.ম()` (a struct field itself
                    // indexed/called) fell straight through to the
                    // stdlib-constant lookup below, silently landing on
                    // `Ty::Unknown` for any local struct field access and
                    // making the *next* suffix guess the wrong shape (e.g.
                    // `[কী]` on an `Unknown` base defaults to expecting a
                    // `সংখ্যা` index even when the field is a `ম্যাপ[লেখা,
                    // ...]`).
                    ExprKind::Qualified { module, name } => {
                        match self.lookup(&module.name) {
                            Some(sym) if matches!(&sym.ty, Ty::Struct(_, _)) => {
                                let Ty::Struct(sname, _) = sym.ty.clone() else {
                                    unreachable!()
                                };
                                match self.structs.get(&sname) {
                                    Some(fields) => {
                                        match fields.iter().find(|(n, _)| n == &name.name) {
                                            Some((_, ft)) => ft.clone(),
                                            None => {
                                                self.err(
                                                    name.pos,
                                                    format!(
                                                        "'{}' তথ্যে ফিল্ড '{}' নেই",
                                                        sname, name.name
                                                    ),
                                                );
                                                Ty::Err
                                            }
                                        }
                                    }
                                    None => Ty::Err,
                                }
                            }
                            // A local of erased/poisoned type — the field
                            // read is deferred, and so is whatever suffix
                            // chains onto it.
                            Some(sym) if matches!(&sym.ty, Ty::Unknown | Ty::Err) => Ty::Unknown,
                            Some(sym) => {
                                let bt = sym.ty.clone();
                                self.err(
                                    name.pos,
                                    format!("'{}' টাইপের উপর ফিল্ড অ্যাক্সেস করা যায় না", bt),
                                );
                                Ty::Err
                            }
                            None => match stdlib_lookup(&module.name, &name.name) {
                                Some(StdSig::Const(t)) => t,
                                _ => Ty::Unknown,
                            },
                        }
                    }
                    _ => self.expr(base).unwrap_or(Ty::Unknown),
                };
                for s in sfx {
                    match s {
                        Suffix::Call(type_args, args, cpos) => {
                            let name = match callable.take() {
                                Some(n) => n,
                                None => {
                                    // No name to resolve — the callee is an
                                    // arbitrary expression (`টেবিল[০](x)`,
                                    // `d.f(x)`). Dispatch on its *type*
                                    // instead: any `Ty::Func` value is
                                    // callable wherever it came from.
                                    cur = match &cur {
                                        Ty::Func(params, ret) => {
                                            let (params, ret) = (params.clone(), (**ret).clone());
                                            let label = format!("{}", cur);
                                            self.check_call_args(&label, &params, ret, *cpos, args)
                                        }
                                        // Already-reported error, or a type
                                        // erased by generics — stay quiet
                                        // rather than pile on a cascade.
                                        Ty::Unknown | Ty::Err => {
                                            for a in args {
                                                let _ = self.expr(a);
                                            }
                                            Ty::Unknown
                                        }
                                        _ => {
                                            self.err(*cpos, "এটি কলযোগ্য ফাংশন নয়");
                                            for a in args {
                                                let _ = self.expr(a);
                                            }
                                            Ty::Err
                                        }
                                    };
                                    continue;
                                }
                            };
                            // A local variable holding a function value
                            // shadows a same-named top-level ফাংশন — see
                            // `call_indirect`.
                            let indirect = self.lookup(&name).and_then(|b| match &b.ty {
                                Ty::Func(params, ret) => Some((params.clone(), (**ret).clone())),
                                _ => None,
                            });
                            cur = match indirect {
                                Some((params, ret)) => {
                                    self.call_indirect(&name, &params, ret, *cpos, args)
                                }
                                None => self.call(&name, *cpos, args),
                            };
                        }
                        Suffix::Field(fname) => {
                            // `parse_primary` folds `a.b` into `Qualified`,
                            // so a Field suffix is always the third-or-later
                            // segment (`a.b.c`) — the base's name no longer
                            // describes what a following `(` would call.
                            callable = None;
                            let field_ty = match &cur {
                                Ty::Struct(sname, _) => match self.structs.get(sname) {
                                    Some(fields) => {
                                        match fields.iter().find(|(n, _)| n == &fname.name) {
                                            Some((_, ft)) => ft.clone(),
                                            None => {
                                                self.err(
                                                    fname.pos,
                                                    format!(
                                                        "'{}' তথ্যে ফিল্ড '{}' নেই",
                                                        sname, fname.name
                                                    ),
                                                );
                                                Ty::Err
                                            }
                                        }
                                    }
                                    None => Ty::Err,
                                },
                                Ty::Map(k, v) => {
                                    // Built-in methods on Map
                                    match fname.name.as_str() {
                                        "আছে_কি" => {
                                            Ty::Func(vec![(**k).clone()], Box::new(Ty::Bool))
                                        }
                                        "খুলুন_বি" => {
                                            Ty::Func(vec![(**k).clone()], Box::new((**v).clone()))
                                        }
                                        _ => {
                                            self.err(
                                                fname.pos,
                                                format!("'{}' মেথড 'ম্যাম'-এ নেই", fname.name),
                                            );
                                            Ty::Err
                                        }
                                    }
                                }
                                Ty::Arr(elem) => {
                                    // Built-in methods on Array
                                    match fname.name.as_str() {
                                        "দৈর্ঘ্য" => {
                                            Ty::Func(vec![], Box::new(Ty::Num))
                                        }
                                        "পুশ" => {
                                            Ty::Func(vec![(**elem).clone()], Box::new(Ty::Null))
                                        }
                                        "পপ" => Ty::Func(vec![], Box::new((**elem).clone())),
                                        _ => {
                                            self.err(
                                                fname.pos,
                                                format!("'{}' মেথড 'অ্যারে'-এ নেই", fname.name),
                                            );
                                            Ty::Err
                                        }
                                    }
                                }
                                Ty::Enum(ename, _) => {
                                    // Built-in methods on Option enum
                                    if ename == "বিকল্প" {
                                        match fname.name.as_str() {
                                            "আছে_বি" => {
                                                Ty::Func(vec![], Box::new(Ty::Bool))
                                            }
                                            "খুলুন_বি" => {
                                                Ty::Func(vec![], Box::new(Ty::Unknown))
                                            } // payload type unknown
                                            _ => {
                                                self.err(
                                                    fname.pos,
                                                    format!("'{}' মেথড 'বিকল্প'-এ নেই", fname.name),
                                                );
                                                Ty::Err
                                            }
                                        }
                                    } else {
                                        self.err(
                                            fname.pos,
                                            format!("'{}' টাইপের উপর ফিল্ড অ্যাক্সেস করা যায় না", cur),
                                        );
                                        Ty::Err
                                    }
                                }
                                Ty::Unknown | Ty::Err => Ty::Unknown,
                                other => {
                                    self.err(
                                        fname.pos,
                                        format!("'{}' টাইপের উপর ফিল্ড অ্যাক্সেস করা যায় না", other),
                                    );
                                    Ty::Err
                                }
                            };
                            cur = field_ty;
                        }
                        Suffix::Index(ix, ipos) => {
                            callable = None;
                            let it = self.expr(ix).unwrap_or(Ty::Unknown);
                            let expected_idx = match &cur {
                                Ty::Map(k, _) => (**k).clone(),
                                _ => Ty::Num,
                            };
                            if !poisoned(&it) && it != expected_idx && !poisoned(&expected_idx) {
                                self.err(
                                    *ipos,
                                    format!(
                                        "ইনডেক্স '{}' টাইপের হতে হবে, '{}' পাওয়া গেছে",
                                        expected_idx, it
                                    ),
                                );
                            }
                            cur = match cur {
                                Ty::Arr(t) => *t,
                                Ty::Txt => Ty::Ch,
                                Ty::Map(_, ref v) => (**v).clone(),
                                Ty::Unknown | Ty::Err => Ty::Unknown,
                                other => {
                                    self.err(
                                        *ipos,
                                        format!("শুধু অ্যারে, লেখা বা ম্যাপ ইনডেক্স করা যায়, '{}' নয়", other),
                                    );
                                    Ty::Err
                                }
                            };
                        }
                        Suffix::TupleIndex(idx, pos) => {
                            callable = None;
                            cur = match cur {
                                Ty::Tuple(items) => {
                                    if let Some(item) = items.get(*idx as usize) {
                                        item.clone()
                                    } else {
                                        self.err(*pos, format!("টাপল ইন্ডেক্স {} বাইরে", idx));
                                        Ty::Err
                                    }
                                }
                                Ty::Struct(sname, _) => {
                                    // Check if it's a tuple struct (for now just return Unknown)
                                    self.err(
                                        *pos,
                                        format!(
                                            "টাপল ইন্ডেক্স অ্যাক্সেস এখনো সমর্থিত নয় (টাইপ: {})",
                                            sname
                                        ),
                                    );
                                    Ty::Err
                                }
                                Ty::Unknown | Ty::Err => Ty::Unknown,
                                other => {
                                    self.err(
                                        *pos,
                                        format!("'{}' টাইপের উপর টাপল ইন্ডেক্স অ্যাক্সেস করা যায় না", other),
                                    );
                                    Ty::Err
                                }
                            };
                        }
                    }
                }
                cur
            }
            ExprKind::Match(m) => self.check_match(m),
            ExprKind::Tuple(items) => {
                let mut tys = Vec::new();
                for item in items {
                    tys.push(self.expr(item).unwrap_or(Ty::Unknown));
                }
                Ty::Tuple(tys)
            }
            ExprKind::Nested(block) => {
                self.scopes.push(HashMap::new());
                let mut result = Ty::Null;
                for stmt in &block.stmts {
                    result = self.check_stmt(stmt);
                }
                self.scopes.pop();
                result
            }
        })
    }

    /// `মিলাও scrutinee { pattern => body, ... }` as an expression: every arm
    /// must agree on a result type (like `যদি`, but value-producing), and —
    /// unlike `যদি` — coverage of the scrutinee's এনাম variants is checked
    /// (a `_` wildcard arm satisfies it for whatever variants remain).
    fn check_match(&mut self, m: &MatchExpr) -> Ty {
        let st = self.expr(&m.scrutinee).unwrap_or(Ty::Unknown);
        let ename = match &st {
            Ty::Enum(n, _) => Some(n.clone()),
            Ty::Unknown | Ty::Err => None,
            other => {
                self.err(
                    m.pos,
                    format!(
                        "'মিলাও'-এর স্ক্রুটিনি একটি 'এনাম' টাইপের হতে হবে, পেয়েছে '{}'",
                        other
                    ),
                );
                None
            }
        };
        let variants: Vec<(String, Vec<Ty>)> = ename
            .as_ref()
            .and_then(|n| self.enums.get(n).cloned())
            .unwrap_or_default();

        let pre = self.snapshot();
        let mut covered: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut has_wildcard = false;
        let mut result: Option<Ty> = None;
        let mut arm_snapshots: Vec<Vec<HashMap<String, Binding>>> = Vec::new();

        if m.arms.is_empty() {
            self.err(m.pos, "'মিলাও'-এ অন্তত একটি শাখা থাকতে হবে".to_string());
        }

        for arm in &m.arms {
            self.restore(pre.clone());
            self.scopes.push(HashMap::new());
            // A `_` arm matches everything, so any arm after it — another
            // `_` or a variant pattern alike — can never run. Silently
            // accepting it would let a typo (a variant pattern placed after
            // `_` by mistake) look like it does something when it never
            // fires.
            let arm_pos = match &arm.pattern {
                Pattern::Wildcard(p) => *p,
                Pattern::Variant { pos, .. } => *pos,
                Pattern::Tuple(_, p) => *p,
                Pattern::Qualified { pos, .. } => *pos,
                Pattern::Literal(_, p) => *p,
            };
            if has_wildcard {
                self.err(
                    arm_pos,
                    "'_'-এর পরের এই শাখা কখনো পৌঁছাবে না — '_' ইতিমধ্যে বাকি সব ধরেছে".to_string(),
                );
            }
            match &arm.pattern {
                Pattern::Wildcard(_) => {
                    has_wildcard = true;
                }
                Pattern::Variant { name, binds, pos } => {
                    if !covered.insert(name.name.clone()) {
                        self.err(
                            *pos,
                            format!("'{}' প্যাটার্ন একাধিকবার — অপ্রয়োজনীয় শাখা", name.name),
                        );
                    }
                    match variants.iter().find(|(vn, _)| vn == &name.name) {
                        Some((_, payload)) => {
                            if payload.len() != binds.len() {
                                self.err(
                                    *pos,
                                    format!(
                                        "'{}' প্যাটার্নে {}টি বাইন্ডিং দরকার, {}টি দেওয়া হয়েছে",
                                        name.name,
                                        bn_num(payload.len() as u32),
                                        bn_num(binds.len() as u32)
                                    ),
                                );
                            }
                            for (bind, ty) in binds.iter().zip(payload.iter()) {
                                self.define_var(bind, ty.clone(), false);
                                self.types
                                    .decl
                                    .insert(bind as *const Ident as usize, ty.clone());
                            }
                        }
                        None => {
                            if ename.is_some() {
                                self.err(*pos, format!("'{}' নামে কোনো ভ্যারিয়েন্ট নেই", name.name));
                            }
                        }
                    }
                }
                Pattern::Qualified {
                    variant,
                    binds,
                    pos,
                    ..
                } => {
                    if !covered.insert(variant.name.clone()) {
                        self.err(
                            *pos,
                            format!("'{}' প্যাটার্ন একাধিকবার — অপ্রয়োজনীয় শাখা", variant.name),
                        );
                    }
                    match variants.iter().find(|(vn, _)| vn == &variant.name) {
                        Some((_, payload)) => {
                            if payload.len() != binds.len() {
                                self.err(
                                    *pos,
                                    format!(
                                        "'{}' প্যাটার্নে {}টি বাইন্ডিং দরকার, {}টি দেওয়া হয়েছে",
                                        variant.name,
                                        bn_num(payload.len() as u32),
                                        bn_num(binds.len() as u32)
                                    ),
                                );
                            }
                            for (bind, ty) in binds.iter().zip(payload.iter()) {
                                self.define_var(bind, ty.clone(), false);
                                self.types
                                    .decl
                                    .insert(bind as *const Ident as usize, ty.clone());
                            }
                        }
                        None => {
                            if ename.is_some() {
                                self.err(*pos, format!("'{}' নামে কোনো ভ্যারিয়েন্ট নেই", variant.name));
                            }
                        }
                    }
                }
                Pattern::Literal(lit, _) => {
                    // Literal pattern - treat as wildcard for exhaustiveness
                    has_wildcard = true;
                }
                Pattern::Tuple(patterns, _) => {
                    // Tuple pattern - check against tuple type
                    has_wildcard = true;
                    // For now, just define variables in tuple pattern
                    for pat in patterns {
                        match pat {
                            Pattern::Wildcard(_) => {}
                            Pattern::Variant { name, binds, .. } if binds.is_empty() => {
                                // Simple identifier in tuple pattern
                                // We can't easily check types without the scrutinee type here
                                // Just define with Unknown type for now
                                self.define_var(name, Ty::Unknown, false);
                            }
                            _ => {}
                        }
                    }
                }
            }
            let at = self.expr(&arm.body).unwrap_or(Ty::Unknown);
            match &result {
                None => result = Some(at),
                Some(prev) => {
                    if !unify(prev, &at) {
                        self.err(
                            arm.body.pos,
                            format!(
                                "'মিলাও'-এর সব শাখা একই টাইপ ফেরত দিতে হবে — '{}' প্রত্যাশিত, '{}' পাওয়া গেছে",
                                prev, at
                            ),
                        );
                    } else if matches!(prev, Ty::Unknown) && !matches!(at, Ty::Unknown | Ty::Err) {
                        // An arm reading through a generic payload erases to
                        // `Unknown` and so names no type for the whole
                        // `মিলাও`. A later concrete arm does — take it, so
                        // `ধরি ফল = মিলাও ...` still infers something usable.
                        result = Some(at);
                    }
                }
            }
            self.scopes.pop();
            arm_snapshots.push(self.snapshot());
        }

        if !has_wildcard {
            let missing: Vec<&str> = variants
                .iter()
                .map(|(vn, _)| vn.as_str())
                .filter(|vn| !covered.contains(*vn))
                .collect();
            if !missing.is_empty() {
                self.err(
                    m.pos,
                    format!(
                        "'মিলাও' সব ভ্যারিয়েন্ট কভার করে না — বাকি: {} (অথবা '_' শাখা যোগ করুন)",
                        missing.join(", ")
                    ),
                );
            }
        }

        self.restore(pre.clone());
        if !arm_snapshots.is_empty() {
            self.merge_match_arms(&pre, &arm_snapshots);
        }
        result.unwrap_or(Ty::Unknown)
    }

    /// N-ary generalization of `merge_branches` for `মিলাও`'s arms: a
    /// binding ends up `moved` if it was moved in *any* arm — the same
    /// conservative union `যদি`/`নাহলে` uses for two branches.
    fn merge_match_arms(
        &mut self,
        base: &[HashMap<String, Binding>],
        arms: &[Vec<HashMap<String, Binding>>],
    ) {
        for (ia, base_scope) in base.iter().enumerate() {
            let names: Vec<String> = base_scope.keys().cloned().collect();
            for name in names {
                let moved_by = arms.iter().find_map(|snap| {
                    snap.get(ia)
                        .and_then(|s| s.get(&name))
                        .filter(|b| b.moved)
                        .map(|b| b.moved_by.clone())
                });
                if let Some(mb) = moved_by {
                    if let Some(live_scope) = self.scopes.get_mut(ia) {
                        if let Some(lb) = live_scope.get_mut(&name) {
                            lb.moved = true;
                            lb.moved_by = mb;
                        }
                    }
                }
            }
        }
    }

    fn binary(&mut self, op: BinOp, lt: Ty, rt: Ty, pos: Pos) -> Ty {
        use BinOp::*;
        if poisoned(&lt) || poisoned(&rt) {
            return Ty::Unknown;
        }
        let arith_num = |ck: &mut Ck, lt: &Ty, rt: &Ty| -> Ty {
            if numeric(lt) && numeric(rt) {
                if *lt == Ty::Num && *rt == Ty::Num {
                    Ty::Num
                } else {
                    Ty::Dec
                }
            } else {
                ck.err(
                    pos,
                    format!(
                        "'{}' অপারেটর ('{}', '{}')-এর জন্য সংজ্ঞায়িত নয়",
                        op_sym(op),
                        lt,
                        rt
                    ),
                );
                Ty::Err
            }
        };
        match op {
            And | Or => {
                if lt == Ty::Bool && rt == Ty::Bool {
                    Ty::Bool
                } else {
                    self.err(pos, "লজিক্যাল অপারেটরের অপারেন্ড 'বুলিয়ান' হতে হবে");
                    Ty::Err
                }
            }
            Eq | Neq => {
                if lt == rt || (numeric(&lt) && numeric(&rt)) {
                    Ty::Bool
                } else {
                    self.err(pos, format!("তুলনা সম্ভব নয় — '{}' বনাম '{}'", lt, rt));
                    Ty::Err
                }
            }
            Lt | Gt | Le | Ge => {
                if numeric(&lt) && numeric(&rt) {
                    Ty::Bool
                } else if lt == Ty::Txt && rt == Ty::Txt {
                    Ty::Bool
                } else if lt == Ty::Ch && rt == Ty::Ch {
                    // Ordinal comparison by Unicode scalar value, same as
                    // Rust's `char: Ord` — a lexer written in Kolom needs
                    // range checks like `c >= '০' এবং c <= '৯'` for digit/
                    // Unicode-block classification, exactly the technique
                    // kolom-lexer itself uses (`is_bangla_block` etc.).
                    Ty::Bool
                } else {
                    self.err(
                        pos,
                        format!("তুলনায় সংখ্যা, লেখা বা অক্ষর প্রত্যাশিত — '{}' বনাম '{}'", lt, rt),
                    );
                    Ty::Err
                }
            }
            Sub | Mul | Div | Mod => arith_num(self, &lt, &rt),
            Add => {
                if numeric(&lt) && numeric(&rt) {
                    if lt == Ty::Num && rt == Ty::Num {
                        Ty::Num
                    } else {
                        Ty::Dec
                    }
                } else if lt == Ty::Txt && rt == Ty::Txt {
                    Ty::Txt
                } else if let (Ty::Arr(a), Ty::Arr(b)) = (&lt, &rt) {
                    if a == b {
                        lt.clone()
                    } else {
                        self.err(
                            pos,
                            format!("অ্যারে কনক্যাটিনেশনে একই টাইপ লাগে — '{}' বনাম '{}'", lt, rt),
                        );
                        Ty::Err
                    }
                } else {
                    self.err(
                        pos,
                        format!("'+' অপারেটর ('{}', '{}')-এর জন্য সংজ্ঞায়িত নয়", lt, rt),
                    );
                    Ty::Err
                }
            }
        }
    }

    fn call(&mut self, name: &str, pos: Pos, args: &[Expr]) -> Ty {
        // Struct constructor: Name(args...) where Name is a declared struct
        if self.structs.contains_key(name) {
            let fields: Vec<(String, Ty)> = self.structs[name].clone();
            if fields.len() != args.len() {
                self.err(
                    pos,
                    format!(
                        "'{}' তথ্যে {}টি ফিল্ড আছে, {}টি আর্গুমেন্ট দেওয়া হয়েছে",
                        name,
                        bn_num(fields.len() as u32),
                        bn_num(args.len() as u32)
                    ),
                );
                return Ty::Struct(name.to_string(), vec![]);
            }
            let mut inferred: Vec<Ty> = Vec::new();
            for (i, ((fname, fty), a)) in fields.iter().zip(args.iter()).enumerate() {
                let at = self.expr(a).unwrap_or(Ty::Unknown);
                if !unify(fty, &at) {
                    self.err(
                        a.pos,
                        format!(
                            "'{}'-এর ফিল্ড #{} '{}' টাইপ অমিল — '{}' প্রত্যাশিত, '{}' পাওয়া গেছে",
                            name,
                            bn_num((i + 1) as u32),
                            fname,
                            fty,
                            at
                        ),
                    );
                }
                if matches!(fty, Ty::Unknown) {
                    inferred.push(at);
                }
            }
            let nparams = self.struct_type_params.get(name).copied().unwrap_or(0);
            if nparams > 0 {
                inferred.truncate(nparams);
                while inferred.len() < nparams {
                    inferred.push(Ty::Unknown);
                }
                return Ty::Struct(name.to_string(), inferred);
            }
            return Ty::Struct(name.to_string(), vec![]);
        }
        // এনাম variant constructor: বৃত্ত(args...) where বৃত্ত is a declared
        // variant. Unlike a struct, the result type is the *owning এনাম*,
        // not the variant itself — there is no per-variant type.
        if let Some(ename) = self.variant_to_enum.get(name).cloned() {
            let payload: Vec<Ty> = self.enums[&ename]
                .iter()
                .find(|(vn, _)| vn == name)
                .map(|(_, p)| p.clone())
                .unwrap_or_default();
            if payload.len() != args.len() {
                self.err(
                    pos,
                    format!(
                        "'{}' ভ্যারিয়েন্টে {}টি পেলোড আছে, {}টি আর্গুমেন্ট দেওয়া হয়েছে",
                        name,
                        bn_num(payload.len() as u32),
                        bn_num(args.len() as u32)
                    ),
                );
                return Ty::Enum(ename, vec![]);
            }
            for (i, (pty, a)) in payload.iter().zip(args.iter()).enumerate() {
                let at = self.expr(a).unwrap_or(Ty::Unknown);
                if !unify(pty, &at) {
                    self.err(
                        a.pos,
                        format!(
                            "'{}'-এর আর্গুমেন্ট #{} টাইপ অমিল — '{}' প্রত্যাশিত, '{}' পাওয়া গেছে",
                            name,
                            bn_num((i + 1) as u32),
                            pty,
                            at
                        ),
                    );
                }
            }
            // Infer generic type arguments from actual argument types for generic
            // enums like `বিকল্প<T>`: map each type parameter in the payload to
            // the corresponding actual argument type.
            let nparams = self.enum_type_params.get(&ename).copied().unwrap_or(0);
            if nparams > 0 {
                let mut inferred: Vec<Ty> = Vec::new();
                for (pty, a) in payload.iter().zip(args.iter()) {
                    let at = self.expr(a).unwrap_or(Ty::Unknown);
                    if let Ty::Struct(tname, targs) = pty {
                        if targs.is_empty() && self.type_params_in_scope.contains(tname) {
                            inferred.push(at);
                            continue;
                        }
                    }
                    inferred.push(Ty::Unknown);
                }
                while inferred.len() < nparams {
                    inferred.push(Ty::Unknown);
                }
                return Ty::Enum(ename, inferred);
            }
            return Ty::Enum(ename, vec![]);
        }
        if let Some((module, item)) = name.split_once("::") {
            return self.call_stdlib(module, item, pos, args);
        }
        match name {
            "ম্যাপ_তৈরি" => {
                if !args.is_empty() {
                    self.err(pos, "'ম্যাপ_তৈরি' কোনো আর্গুমেন্ট নেয় না".to_string());
                }
                Ty::Unknown
            }
            "চাবি_গুলো" => {
                if args.len() != 1 {
                    self.err(pos, "'চাবি_গুলো' ১টি আর্গুমেন্ট নেয়".to_string());
                    return Ty::Arr(Box::new(Ty::Txt));
                }
                let t = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                match t {
                    Ty::Map(_, _) | Ty::Unknown | Ty::Err => {}
                    other => self.err(pos, format!("'চাবি_গুলো' ম্যাপ নেয়, '{}' নয়", other)),
                }
                Ty::Arr(Box::new(Ty::Txt))
            }
            "আছে_কি" => {
                if args.len() != 2 {
                    self.err(pos, "'আছে_কি' ২টি আর্গুমেন্ট নেয়".to_string());
                    return Ty::Bool;
                }
                let m = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                if matches!(m, Ty::Map(_, _)) || poisoned(&m) {
                } else {
                    self.err(args[0].pos, format!("'আছে_কি' ম্যাপ নেয়, '{}' নয়", m));
                }
                let _ = self.expr(&args[1]);
                Ty::Bool
            }
            "চাবি_মুছো" => {
                for a in args {
                    let _ = self.expr(a);
                }
                Ty::Null
            }
            "লেখো" => {
                for a in args {
                    let _ = self.expr(a);
                }
                Ty::Null
            }
            // Reads one line from standard input. A builtin rather than a
            // `ফাইল` member, since it reads from the user, not a file.
            "পড়ো_লাইন" => {
                if !args.is_empty() {
                    self.err(pos, "'পড়ো_লাইন' কোনো আর্গুমেন্ট নেয় না".to_string());
                    for a in args {
                        let _ = self.expr(a);
                    }
                }
                Ty::Txt
            }
            "দৈর্ঘ্য" => {
                if args.len() != 1 {
                    self.err(
                        pos,
                        format!(
                            "'দৈর্ঘ্য' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            bn_num(args.len() as u32)
                        ),
                    );
                    return Ty::Num;
                }
                let t = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                match t {
                    Ty::Txt | Ty::Arr(_) | Ty::Map(_, _) | Ty::Unknown | Ty::Err => Ty::Num,
                    other => {
                        self.err(
                            pos,
                            format!("'দৈর্ঘ্য' 'লেখা', অ্যারে বা ম্যাপ নেয়, '{}' নয়", other),
                        );
                        Ty::Num
                    }
                }
            }
            "কপি" => {
                if args.len() != 1 {
                    self.err(
                        pos,
                        format!(
                            "'কপি' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            bn_num(args.len() as u32)
                        ),
                    );
                    return Ty::Err;
                }
                self.expr(&args[0]).unwrap_or(Ty::Unknown)
            }
            // মূল অ্যারে অক্ষত রেখে একটি নতুন সাজানো অ্যারে ফেরত দেয় (`কপি`র
            // মতোই non-mutating) — এভাবে ownership/move-এর জটিলতা এড়ানো যায়,
            // যেটা in-place সর্ট করলে (আর্গুমেন্ট move হলো কিনা) সিদ্ধান্ত নিতে হতো।
            "সাজাও" => {
                if args.len() != 1 {
                    self.err(
                        pos,
                        format!(
                            "'সাজাও' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            bn_num(args.len() as u32)
                        ),
                    );
                    return Ty::Err;
                }
                let t = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                match &t {
                    Ty::Arr(inner) if matches!(**inner, Ty::Num | Ty::Dec | Ty::Txt) => t,
                    Ty::Unknown | Ty::Err => Ty::Unknown,
                    other => {
                        self.err(
                            pos,
                            format!("'সাজাও' 'সংখ্যা[]'/'দশমিক[]'/'লেখা[]' নেয়, '{}' নয়", other),
                        );
                        Ty::Err
                    }
                }
            }
            // অ্যারে-বিল্ডিং-এর একমাত্র উপায় আগে ছিল `arr = arr + [item]` —
            // প্রতিটা কল পুরো অ্যারে কপি করে, তাই n-বার চালালে O(n²)। একটা
            // সেলফ-হোস্টেড লেক্সার/পার্সারের টোকেন-লিস্ট/AST-নোড-লিস্ট বানানোর
            // জন্য এটা বাস্তবে ব্যবহারযোগ্য না (v2-prerequisites.md §৬ দেখুন)।
            // `kl_arr_push` (amortized-growth) রানটাইমে আগে থেকেই ছিল, নেটিভ
            // কোডজেন অ্যারে-লিটারেল বানাতে এটা নিজেই ব্যবহার করে — এখানে শুধু
            // ভাষা-স্তরে উন্মুক্ত করা হলো। ইচ্ছাকৃতভাবে in-place mutate করে
            // (move করে না, `কপি`/`সাজাও`-এর মতোই) — কল-এর পরও `arr` বাইন্ডিং
            // বৈধ ও আপডেটেড থাকে, `try_move_src` লাগে না।
            "যোগ_করো" => {
                if args.len() != 2 {
                    self.err(
                        pos,
                        format!(
                            "'যোগ_করো' ২টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            bn_num(args.len() as u32)
                        ),
                    );
                    return Ty::Err;
                }
                let at = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                let it = self.expr(&args[1]).unwrap_or(Ty::Unknown);
                match &at {
                    Ty::Arr(elem) => {
                        if !unify(elem, &it) {
                            self.err(
                                args[1].pos,
                                format!(
                                    "'যোগ_করো'-এর দ্বিতীয় আর্গুমেন্ট '{}' প্রত্যাশিত, '{}' পাওয়া গেছে",
                                    elem, it
                                ),
                            );
                        }
                    }
                    Ty::Unknown | Ty::Err => {}
                    other => {
                        self.err(
                            args[0].pos,
                            format!("'যোগ_করো' একটা অ্যারে নেয়, '{}' নয়", other),
                        );
                    }
                }
                Ty::Null
            }
            "শেয়ার_করো" => {
                if args.len() != 1 {
                    self.err(
                        pos,
                        format!(
                            "'শেয়ার_করো' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            bn_num(args.len() as u32)
                        ),
                    );
                    return Ty::Err;
                }
                let t = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                self.try_move_src(&args[0], "শেয়ার_করো");
                Ty::Shared(Box::new(t))
            }
            "মান" => {
                if args.len() != 1 {
                    self.err(
                        pos,
                        format!(
                            "'মান' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            bn_num(args.len() as u32)
                        ),
                    );
                    return Ty::Err;
                }
                let t = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                match t {
                    Ty::Shared(inner) => *inner,
                    Ty::Unknown | Ty::Err => Ty::Unknown,
                    other => {
                        self.err(pos, format!("'মান' 'শেয়ার' মান নেয়, '{}' নয়", other));
                        Ty::Err
                    }
                }
            }
            "বসাও" => {
                if args.len() != 2 {
                    self.err(
                        pos,
                        format!(
                            "'বসাও' ২টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            bn_num(args.len() as u32)
                        ),
                    );
                    for a in args {
                        let _ = self.expr(a);
                    }
                    return Ty::Null;
                }
                let cell = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                let inner = match &cell {
                    Ty::Shared(i) => (**i).clone(),
                    Ty::Unknown | Ty::Err => Ty::Unknown,
                    other => {
                        self.err(
                            args[0].pos,
                            format!("'বসাও'-এর প্রথম আর্গুমেন্ট 'শেয়ার' হতে হবে, '{}' নয়", other),
                        );
                        Ty::Err
                    }
                };
                let v = self.expr(&args[1]).unwrap_or(Ty::Unknown);
                if !unify(&inner, &v) {
                    self.err(
                        args[1].pos,
                        format!("'বসাও' টাইপ অমিল — সেল '{}', মান '{}'", inner, v),
                    );
                }
                Ty::Null
            }
            "লেখায়" => {
                if args.len() != 1 {
                    self.err(
                        pos,
                        format!(
                            "'লেখায়' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            bn_num(args.len() as u32)
                        ),
                    );
                    return Ty::Txt;
                }
                let t = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                if matches!(t, Ty::Shared(_)) {
                    self.err(pos, "'লেখায়'-এর আগে 'মান(x)' দিয়ে ভেতরের মান নিন".to_string());
                }
                Ty::Txt
            }
            // `লেখায়`-এর বিপরীত — 'লেখা' পার্স করে 'সংখ্যা'/'দশমিক' দেয়।
            // ব্যর্থ হলে (অসংখ্যাসূচক ইনপুট) রানটাইম ত্রুটি — `চেষ্টা`/`ধরো`
            // দিয়ে ধরা যায়, নীরবে ০ ফেরত দেয় না।
            "সংখ্যায়" | "দশমিকে" => {
                if args.len() != 1 {
                    self.err(
                        pos,
                        format!(
                            "'{}' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            name,
                            bn_num(args.len() as u32)
                        ),
                    );
                    return if name == "সংখ্যায়" {
                        Ty::Num
                    } else {
                        Ty::Dec
                    };
                }
                let t = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                if !matches!(t, Ty::Txt | Ty::Unknown | Ty::Err) {
                    self.err(pos, format!("'{}' 'লেখা' নেয়, '{}' নয়", name, t));
                }
                if name == "সংখ্যায়" {
                    Ty::Num
                } else {
                    Ty::Dec
                }
            }
            // `অক্ষর` আর তার ইউনিকোড স্কেলার ভ্যালুর মধ্যে রূপান্তর। এই
            // জোড়াটা ছাড়া কলমে কোডপয়েন্ট নিয়ে কোনো কাজ করা যায় না —
            // `\u{...}` এস্কেপ ডিকোড করা, বা অক্ষরকে রেঞ্জ-গণিতে ফেলা।
            // সেলফ-হোস্টেড লেক্সারের দুটোই লাগে। ফ্রিজ-নিয়মে (§৬) এটা
            // "সীমাবদ্ধতা শিথিল করা" — আগের কোনো বৈধ প্রোগ্রাম অবৈধ হয় না।
            "কোডে" | "অক্ষরে" => {
                if args.len() != 1 {
                    self.err(
                        pos,
                        format!(
                            "'{}' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                            name,
                            bn_num(args.len() as u32)
                        ),
                    );
                    return if name == "কোডে" {
                        Ty::Num
                    } else {
                        Ty::Ch
                    };
                }
                let t = self.expr(&args[0]).unwrap_or(Ty::Unknown);
                let want = if name == "কোডে" {
                    Ty::Ch
                } else {
                    Ty::Num
                };
                if !poisoned(&t) && t != want {
                    self.err(pos, format!("'{}' '{}' নেয়, '{}' নয়", name, want, t));
                }
                if name == "কোডে" {
                    Ty::Num
                } else {
                    Ty::Ch
                }
            }
            _ => self.call_named_fn(name, pos, args),
        }
    }

    /// Signature-checks a call against `self.funcs` by its exact key —
    /// shared by ordinary bare calls (`যোগ(a, b)`, key `"যোগ"`) and package
    /// calls (`প্যাকেজ.ফাংশন(...)`, key `"প্যাকেজ::ফাংশন"` — package
    /// functions are genuine Kolom code merged in under that mangled key by
    /// `resolve_user_modules`, so they get *this* signature table, not
    /// `stdlib_lookup`'s hand-written one). Split out of `call`'s catch-all
    /// arm so `call_stdlib` can reach it directly without re-entering `call`
    /// and re-triggering its `"::"` split.
    fn call_named_fn(&mut self, name: &str, pos: Pos, args: &[Expr]) -> Ty {
        let sig = match self.funcs.get(name) {
            Some(s) => s.clone(),
            None => {
                let candidates: Vec<String> = self.funcs.keys().cloned().collect();
                let suggestion = find_best_suggestion(name, &candidates);
                let msg = if let Some(sugg) = suggestion {
                    format!("অজানা ফাংশন '{}'. আপনি কি '{}' বোঝাতে চেয়েছেন?", name, sugg)
                } else {
                    format!("অজানা ফাংশন '{}'", name)
                };
                self.err(pos, msg);
                return Ty::Err;
            }
        };
        self.check_call_args(name, &sig.params, sig.ret, pos, args)
    }

    /// Indirect call through a local variable of `Ty::Func` type (`ধরি f =
    /// বর্গ; f(৫)`) — same arity/type checking as `call_named_fn`, just
    /// against a signature read off the variable's type instead of looked
    /// up by name in `self.funcs`.
    fn call_indirect(
        &mut self,
        label: &str,
        params: &[Ty],
        ret: Ty,
        pos: Pos,
        args: &[Expr],
    ) -> Ty {
        self.check_call_args(label, params, ret, pos, args)
    }

    /// Shared arity/per-argument-type checking for a call against a known
    /// signature. `label` is only for error messages — for an indirect call
    /// it names the variable the call went through, not a declared function.
    fn check_call_args(
        &mut self,
        label: &str,
        params: &[Ty],
        ret: Ty,
        pos: Pos,
        args: &[Expr],
    ) -> Ty {
        if params.len() != args.len() {
            self.err(
                pos,
                format!(
                    "'{}' {}টি প্যারামিটার নেয়, {}টি পেয়েছে",
                    label,
                    bn_num(params.len() as u32),
                    bn_num(args.len() as u32)
                ),
            );
            for a in args {
                let _ = self.expr(a);
            }
            return ret;
        }
        for (i, (pt, a)) in params.iter().zip(args.iter()).enumerate() {
            let at = self.expr(a).unwrap_or(Ty::Unknown);
            if !unify(pt, &at) {
                self.err(
                    a.pos,
                    format!(
                        "'{}'-এর আর্গুমেন্ট #{} টাইপ অমিল — '{}' প্রত্যাশিত, '{}' পাওয়া গেছে",
                        label,
                        bn_num((i + 1) as u32),
                        pt,
                        at
                    ),
                );
            }
        }
        ret
    }

    /// `পরম_মান`, `চিহ্ন`, `সর্বনিম্ন`, `সর্বোচ্চ` and `সীমাবদ্ধ` accept
    /// either `সংখ্যা` or `দশমিক` (every argument the same one) and give
    /// back that type. Returns `None` for anything else, leaving it to the
    /// ordinary signature table.
    ///
    /// Kolom has no general overloading, so this is a deliberate special case.
    /// The alternative is a separate name per type, which is where `পরমদ` and
    /// `ছোটদশমিক` came from — names that describe an implementation detail
    /// rather than what the function does.
    ///
    /// Mixed arguments are rejected rather than promoted: nothing else in the
    /// language converts `সংখ্যা` to `দশমিক` on its own, and doing it here
    /// alone would be a surprise.
    fn check_math_overload(&mut self, item: &str, pos: Pos, args: &[Expr]) -> Option<Ty> {
        let arity = match item {
            "পরম_মান" | "চিহ্ন" => 1,
            "সর্বনিম্ন" | "সর্বোচ্চ" => 2,
            "সীমাবদ্ধ" => 3,
            _ => return None,
        };
        if args.len() != arity {
            self.err(
                pos,
                format!(
                    "'গণিত.{}' {}টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                    item,
                    bn_num(arity as u32),
                    bn_num(args.len() as u32)
                ),
            );
            for a in args {
                let _ = self.expr(a);
            }
            return Some(Ty::Err);
        }
        let tys: Vec<Ty> = args
            .iter()
            .map(|a| self.expr(a).unwrap_or(Ty::Unknown))
            .collect();
        if tys.iter().any(|t| matches!(t, Ty::Err | Ty::Unknown)) {
            return Some(Ty::Err);
        }
        if tys.iter().all(|t| matches!(t, Ty::Num)) {
            return Some(Ty::Num);
        }
        if tys.iter().all(|t| matches!(t, Ty::Dec)) {
            return Some(Ty::Dec);
        }
        let shown: Vec<String> = tys.iter().map(|t| t.to_string()).collect();
        self.err(
            pos,
            format!(
                "'গণিত.{}'-এর সব আর্গুমেন্ট একই টাইপের হতে হবে — সবগুলো 'সংখ্যা' অথবা সবগুলো 'দশমিক' ({} পাওয়া গেছে)",
                item,
                shown.join(", ")
            ),
        );
        Some(Ty::Err)
    }

    /// `এলোমেলো_পছন্দ`/`এলোমেলো_মিশ্রণ` accept an array of ANY element
    /// type — unlike `সাজাও` (needs an ordering, restricted to
    /// সংখ্যা/দশমিক/লেখা), picking or shuffling doesn't care what the
    /// elements are. Intercepted here for the same reason as
    /// `check_math_overload`: genuinely type-parametric behaviour the
    /// ordinary fixed-type signature table can't express. Returns `None`
    /// for anything else, leaving it to the ordinary signature table.
    fn check_random_array(&mut self, item: &str, pos: Pos, args: &[Expr]) -> Option<Ty> {
        if !matches!(item, "এলোমেলো_পছন্দ" | "এলোমেলো_মিশ্রণ")
        {
            return None;
        }
        if args.len() != 1 {
            self.err(
                pos,
                format!(
                    "'র‍্যান্ডম.{}' ১টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                    item,
                    bn_num(args.len() as u32)
                ),
            );
            for a in args {
                let _ = self.expr(a);
            }
            return Some(Ty::Err);
        }
        let t = self.expr(&args[0]).unwrap_or(Ty::Unknown);
        match t {
            Ty::Err | Ty::Unknown => Some(Ty::Err),
            Ty::Arr(elem) => Some(if item == "এলোমেলো_পছন্দ" {
                *elem
            } else {
                Ty::Arr(elem)
            }),
            other => {
                self.err(
                    pos,
                    format!(
                        "'র‍্যান্ডম.{}'-এর আর্গুমেন্ট একটি অ্যারে হতে হবে ({} পাওয়া গেছে)",
                        item, other
                    ),
                );
                Some(Ty::Err)
            }
        }
    }

    fn call_stdlib(&mut self, module: &str, item: &str, pos: Pos, args: &[Expr]) -> Ty {
        if !self.imports.contains(module) {
            // Not a stdlib module — a package's functions were merged into
            // `self.funcs` under a mangled `"প্যাকেজ::ফাংশন"` key (see
            // `resolve_user_modules`), so a package call reaches here (via
            // `call`'s `"::"` split) looking exactly like a stdlib one. Try
            // that table before giving up as an unknown module.
            let mangled = format!("{module}::{item}");
            if self.funcs.contains_key(&mangled) {
                return self.call_named_fn(&mangled, pos, args);
            }
            // The module is a real, imported package (has *some* mangled
            // function), just not this item — a much clearer error than the
            // generic "this is your own module, drop the dot" message below,
            // which would be actively wrong advice for a package (packages
            // are meant to be used with the dot).
            let prefix = format!("{module}::");
            if self.funcs.keys().any(|k| k.starts_with(&prefix)) {
                self.err(pos, format!("প্যাকেজ '{}'-এ '{}' নেই", module, item));
                return Ty::Err;
            }
            let msg = self.unknown_module_msg(module);
            self.err(pos, msg);
            return Ty::Err;
        }
        if module == "গ্রাফিক্স" && item == "টিক" {
            return self.check_tick(pos, args);
        }
        if module == "গণিত" {
            if let Some(t) = self.check_math_overload(item, pos, args) {
                return t;
            }
        }
        if module == "র‍্যান্ডম" {
            if let Some(t) = self.check_random_array(item, pos, args) {
                return t;
            }
        }
        let sig = match stdlib_lookup(module, item) {
            Some(StdSig::Fn(p, r)) => (p, r),
            Some(StdSig::Const(_)) => {
                self.err(
                    pos,
                    format!("'{}.{}' একটি কনস্ট্যান্ট — বন্ধনী ছাড়াই ব্যবহার করুন", module, item),
                );
                return Ty::Err;
            }
            None => {
                self.err(pos, format!("মডিউল '{}'-এ '{}' নেই", module, item));
                return Ty::Err;
            }
        };
        if sig.0.len() != args.len() {
            self.err(
                pos,
                format!(
                    "'{}.{}' {}টি আর্গুমেন্ট নেয়, {}টি পেয়েছে",
                    module,
                    item,
                    bn_num(sig.0.len() as u32),
                    bn_num(args.len() as u32)
                ),
            );
            for a in args {
                let _ = self.expr(a);
            }
            return sig.1;
        }
        for (i, (pt, a)) in sig.0.iter().zip(args.iter()).enumerate() {
            let at = self.expr(a).unwrap_or(Ty::Unknown);
            if !unify(pt, &at) {
                self.err(
                    a.pos,
                    format!(
                        "'{}.{}'-এর আর্গুমেন্ট #{} টাইপ অমিল — '{}' প্রত্যাশিত, '{}' পাওয়া গেছে",
                        module,
                        item,
                        bn_num((i + 1) as u32),
                        pt,
                        at
                    ),
                );
            }
        }
        sig.1
    }

    fn check_assign(&mut self, target: &LValue, rhs: &Expr, rt: Ty) {
        // Evaluate the LHS expression to get its type and check if it's assignable
        // We need to check if the LHS is a valid lvalue (variable, field access, index access)
        let lhs_ty = self.expr(&target.base).unwrap_or(Ty::Unknown);

        // For now, just unify the types - full lvalue checking would require more analysis
        if !unify(&lhs_ty, &rt) {
            let message = match &target.base.kind {
                ExprKind::Ident(id) => {
                    format!(
                        "'{}' একটি {}। এখানে {} নির্ধারণ করা যাবে না।",
                        id.name, lhs_ty, rt
                    )
                }
                _ => format!("নির্ধারণ টাইপ অমিল — '{}' প্রত্যাশিত, '{}' পাওয়া গেছে", lhs_ty, rt),
            };
            self.err(rhs.pos, message);
        }
        // TODO: Check if LHS is actually assignable (not a const, not a temporary, etc.)
    }
}

fn numeric(t: &Ty) -> bool {
    matches!(t, Ty::Num | Ty::Dec)
}

fn op_sym(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "+",
        BinOp::Sub => "-",
        BinOp::Mul => "*",
        BinOp::Div => "/",
        BinOp::Mod => "%",
        BinOp::Eq => "==",
        BinOp::Neq => "!=",
        BinOp::Lt => "<",
        BinOp::Gt => ">",
        BinOp::Le => "<=",
        BinOp::Ge => ">=",
        BinOp::And => "এবং",
        BinOp::Or => "অথবা",
    }
}

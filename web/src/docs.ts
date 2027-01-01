// The privacy policy, terms of use and support page, in English and Chinese. Other languages show the English.
// Text may hold [links](url); e-mail addresses become links by themselves.
// Keep the privacy policy in step with the apps (docs/DESIGN.md, "Privacy policy facts").

export type Doc = {
  title: string;
  updated?: string;
  intro: string;
  sections: { h: string; p: (string | string[])[] }[];
};

export type DocName = "privacy" | "terms" | "support";

const privacyEn: Doc = {
  title: "Privacy policy",
  updated: "Last updated: 1 January 2027",
  intro:
    "In short: Eksigo runs on your computer and your phone. Your audio, transcripts and practice stay on your devices. An account is optional. So is the AI, which gets text, never your recordings. No ads, no tracking, no data sold.",
  sections: [
    {
      h: "1. What stays on your devices",
      p: [
        "Downloaded episodes, your own audio and video files, transcripts, your dictation answers and results, My words, what you looked up, your questions to the AI with its answers, listening history and settings are stored on your computer or iPhone. Speech is turned into text on the device itself. We can't see any of it. Removing the app and its data removes it.",
      ],
    },
    {
      h: "2. Accounts are optional",
      p: [
        "You can use Eksigo without an account. To sync between your computer and your iPhone, or to use Eksigo AI, you can sign in with Apple or Google. We then receive:",
        ["Apple's or Google's identifier for you (a number with no personal details in it);", "your e-mail address and name. With Apple you can choose not to share them."],
        "We use them only to recognise your account. We don't send marketing e-mail. On the computer, your sign-in is kept in the macOS Keychain or the Windows Credential Manager.",
      ],
    },
    {
      h: "3. What syncs",
      p: [
        "With an account, our server (api.eksigo.com) keeps your listening history, saved words, missed sentences as text with their times, and practice summaries, so both apps can show them. No audio is ever synced.",
      ],
    },
    {
      h: "4. AI",
      p: [
        "AI features are optional. On the iPhone there is one, Real Talk, and it uses only ChatGPT. They send text, never your recordings: the sentence or word you ask about and the sentences around it, what you typed, your earlier questions about it and the AI's answers to them, an episode's transcript (for Speak), and what you said once it's written down (for Speak, Real Talk, and questions and words you say instead of typing). On the computer, who gets it depends on the AI you pick in Settings › AI:",
        [
          "ChatGPT: the text goes straight from your computer or iPhone to OpenAI, under your own ChatGPT account and OpenAI's terms. Nothing is sent before you connect ChatGPT on that device, and you can disconnect it in Settings. Our server sees neither the text nor your sign-in, which is kept in the Keychain or the Windows Credential Manager.",
          "Eksigo AI: the text goes through our server to DeepSeek, an AI company in China.",
        ],
      ],
    },
    {
      h: "5. Eksigo AI",
      p: [
        "Eksigo AI is our own optional service. Before you first use it, the app tells you who gets the text, and nothing is sent until you agree. You can stop using it at any time.",
        [
          "Our server passes the text on and doesn't store or log it. It keeps the date, the feature, the amount of text and what it cost, to count how much you've used.",
          "DeepSeek gets the text and a random ID, never your name, e-mail address or IP address.",
          "DeepSeek handles the text in China, where data protection law is different, under [its own privacy policy](https://cdn.deepseek.com/policies/en-US/deepseek-privacy-policy.html). Its published terms don't say how long it keeps text sent this way, and don't rule out using it to improve its models.",
        ],
        "So please don't use Eksigo AI for anything private or sensitive, such as a Real Talk conversation about health or money.",
      ],
    },
    {
      h: "6. Paying for Eksigo AI",
      p: [
        "Plans are sold through Onelink, which belongs to Stripe. You give your payment details, e-mail address and billing address to them, not to us, and they handle them under [their own privacy policy](https://onelink.com/privacy). We never see your full card number.",
        "We give Stripe your Eksigo account number, so the plan reaches the right account. Our server keeps Stripe's numbers for your purchase, which plan it is and until when it's paid. To answer questions and give refunds, we can look up your purchase at Stripe, including the name, e-mail address and country you gave there.",
      ],
    },
    {
      h: "7. What the apps download",
      p: [
        "Podcast audio comes straight from its publishers' servers, which see your IP address, as with any podcast app. So does artwork on the computer. The iPhone app asks our server for artwork first, since some publishers can't be reached everywhere; our server fetches and keeps a small copy of the picture, and the request is in the server logs like any other. If that doesn't work, the phone asks the publisher. Searching uses Apple's public podcast directory. The speech model and phrase translator come from Hugging Face (or its mirror, hf-mirror.com), dictionaries from our server, and desktop updates from GitHub. None of these requests include your account.",
      ],
    },
    {
      h: "8. Server logs",
      p: ["To prevent abuse and fix problems, our server keeps request logs (time, request and IP address). Old entries are overwritten as the logs fill up. They contain no audio and nothing you typed or said."],
    },
    {
      h: "9. What we don't do",
      p: [
        [
          "No ads and no advertising identifiers;",
          "no tracking across apps or websites;",
          "no selling or renting of personal data;",
          "no third-party analytics. This website sets no cookies; it only remembers your language in your browser.",
        ],
      ],
    },
    {
      h: "10. Deleting your account",
      p: [
        "In the desktop app, go to Settings › Account and sync › Delete account; in the iPhone app, the Me tab › Delete account. This ends your Eksigo AI plan, if you have one, and deletes your account and everything synced to our server right away. Copies in our nightly backups are gone after 14 days.",
        "Stripe and Onelink keep records of payments for as long as the law requires. Text already sent to OpenAI or DeepSeek is covered by their policies.",
      ],
    },
    {
      h: "11. Who is responsible, and your rights",
      p: [
        "Eksigo is made and run by Jiawei Wu, an independent developer, who is responsible for your data. We use it only to provide what you asked for (your account, sync and Eksigo AI) and to keep the server safe. You can ask us for a copy of it, or to correct or delete it: support@eksigo.com. Depending on where you live, you can also complain to your data protection authority; in the UK, that's the [ICO](https://ico.org.uk/make-a-complaint/).",
      ],
    },
    {
      h: "12. Children",
      p: ["Eksigo isn't directed at children under 13, and we don't knowingly collect their personal information."],
    },
    {
      h: "13. Changes and contact",
      p: ["If this policy changes in an important way, we'll say so here and in the apps. Questions: support@eksigo.com."],
    },
  ],
};

const privacyZh: Doc = {
  title: "隐私政策",
  updated: "更新日期：2027 年 1 月 1 日",
  intro: "简单来说：Eksigo 在你的电脑和手机上运行。你的音频、文字稿和练习记录都保存在你的设备上。账户是可选的。AI 也是可选的，它只会收到文字，不会收到你的录音。我们不投放广告，不追踪你，也不出售任何数据。",
  sections: [
    {
      h: "1. 保存在你设备上的数据",
      p: ["下载的节目、你自己的音频和视频文件、文字稿、听写的答案和结果、我的单词、你查过的内容、你问 AI 的问题和它的回答、收听记录和设置，都保存在你的电脑或 iPhone 上。语音在设备本身上转成文字。我们看不到这些内容。删除 App 及其数据即可全部删除。"],
    },
    {
      h: "2. 账户是可选的",
      p: [
        "不登录也能使用 Eksigo。如果想在电脑和 iPhone 之间同步，或使用 Eksigo AI，可以用 Apple 或 Google 登录。登录时我们会收到：",
        ["Apple 或 Google 提供的用户标识（一串不含个人信息的编号）；", "你的电子邮箱和姓名。使用 Apple 登录时可以选择不分享。"],
        "我们只用它们识别你的账户，不会发送营销邮件。在电脑上，登录信息保存在 macOS 钥匙串或 Windows 凭据管理器中。",
      ],
    },
    {
      h: "3. 同步的内容",
      p: ["登录后，我们的服务器（api.eksigo.com）会保存你的收听记录、生词、漏听的句子（文字和时间）以及练习汇总，让两个 App 都能看到。音频永远不会同步。"],
    },
    {
      h: "4. AI",
      p: [
        "AI 功能是可选的。iPhone 上只有实战对话使用 AI，而且只用 ChatGPT。它只发送文字，从不发送你的录音：你问到的句子或单词和前后几句、你打的内容、你之前就此问过的问题和 AI 的回答、单集的文字稿（用于口述），以及你说的话转成的文字（用于口述、实战对话、语音提问和语音查词）。在电脑上，谁会收到这些文字，取决于你在「设置 › AI」里选择的 AI：",
        [
          "ChatGPT：文字从你的电脑或 iPhone 直接发送给 OpenAI，使用你自己的 ChatGPT 账户，适用 OpenAI 的条款。在某台设备上连接 ChatGPT 之前，不会从那台设备发送任何内容；你可以在「设置」里断开连接。我们的服务器看不到这些文字，也看不到你的登录信息；登录信息保存在钥匙串或 Windows 凭据管理器中。",
          "Eksigo AI：文字经我们的服务器发送给中国的 AI 公司 DeepSeek。",
        ],
      ],
    },
    {
      h: "5. Eksigo AI",
      p: [
        "Eksigo AI 是我们自己提供的可选服务。第一次使用前，App 会告诉你谁会收到文字；在你同意之前，不会发送任何内容。你可以随时停止使用。",
        [
          "我们的服务器只转发文字，不保存，也不写入日志。服务器会记录日期、使用的功能、文字量和费用，用来计算你的用量。",
          "DeepSeek 会收到文字和一个随机编号，不会收到你的姓名、电子邮箱或 IP 地址。",
          "DeepSeek 在中国处理这些文字，那里的数据保护法律可能与你所在地不同，并适用[它自己的隐私政策](https://cdn.deepseek.com/policies/en-US/deepseek-privacy-policy.html)。它公开的条款没有说明这样发送的文字会保存多久，也没有排除用这些文字改进模型的可能。",
        ],
        "因此，请不要用 Eksigo AI 处理私密或敏感的内容，例如谈到健康或财务的实战对话。",
      ],
    },
    {
      h: "6. 购买 Eksigo AI",
      p: [
        "套餐通过 Stripe 旗下的 Onelink 销售。你的付款信息、电子邮箱和账单地址由你直接提供给他们，而不是我们，并适用[他们自己的隐私政策](https://onelink.com/privacy)。我们看不到你的完整卡号。",
        "我们会把你的 Eksigo 账户编号提供给 Stripe，让套餐对应到正确的账户。我们的服务器会保存 Stripe 为这次购买生成的编号、套餐类型和付费到期日。为了回答问题和办理退款，我们可以在 Stripe 查看你的购买记录，包括你在那里填写的姓名、电子邮箱和国家或地区。",
      ],
    },
    {
      h: "7. App 会下载的内容",
      p: ["播客的音频直接从发布方的服务器下载，这些服务器可以看到你的 IP 地址，和其他播客 App 一样；电脑上的封面也是如此。有些发布方的服务器并非在所有地方都能访问，所以 iPhone App 会先向我们的服务器请求封面：我们的服务器会下载并保存一张缩小的图片，这个请求和其他请求一样会出现在服务器日志里。如果不成功，手机会直接向发布方请求。搜索播客使用 Apple 的公开播客目录。语音模型和短语翻译器从 Hugging Face（或其镜像 hf-mirror.com）下载，词典从我们的服务器下载，桌面版的更新从 GitHub 下载。这些请求都不包含你的账户。"],
    },
    {
      h: "8. 服务器日志",
      p: ["为了防止滥用和排查故障，我们的服务器会保留请求日志（时间、请求地址和 IP 地址），写满后旧记录会被覆盖。日志不包含音频，也不包含你打的或说的内容。"],
    },
    {
      h: "9. 我们不做的事",
      p: [["不投放广告，不使用广告标识符；", "不跨 App 或网站追踪你；", "不出售、不出租任何个人数据；", "不使用第三方统计。本网站不设置 Cookie，只在你的浏览器里记住你选择的语言。"]],
    },
    {
      h: "10. 删除账户",
      p: [
        "在桌面 App 中，前往「设置 › 账户与同步 › 删除账户」；在 iPhone App 中，前往「我的 › 删除账户」。删除时，如果你有 Eksigo AI 套餐，它会随之终止；你的账户和所有同步到我们服务器的数据会立即删除。每晚备份中的副本会在 14 天后清除。",
        "Stripe 和 Onelink 会按法律要求的期限保留付款记录。已经发送给 OpenAI 或 DeepSeek 的文字，适用它们各自的政策。",
      ],
    },
    {
      h: "11. 谁负责，以及你的权利",
      p: [
        "Eksigo 由独立开发者 Jiawei Wu 开发和运营，并对你的数据负责。我们只把你的数据用于提供你需要的服务（账户、同步和 Eksigo AI），以及保护服务器的安全。你可以向我们索取数据副本，或要求更正、删除：support@eksigo.com。根据你所在的地区，你也可以向当地的数据保护机构投诉；在英国是 [ICO](https://ico.org.uk/make-a-complaint/)。",
      ],
    },
    {
      h: "12. 儿童",
      p: ["Eksigo 不面向 13 岁以下的儿童，我们不会有意收集儿童的个人信息。"],
    },
    {
      h: "13. 变更与联系",
      p: ["本政策如有重要变更，我们会在本页面和 App 内告知。有任何问题，请发邮件至 support@eksigo.com。"],
    },
  ],
};

const termsEn: Doc = {
  title: "Terms of use",
  updated: "Last updated: 16 December 2026",
  intro: "Welcome to Eksigo. By using the apps you agree to these terms.",
  sections: [
    {
      h: "1. The apps",
      p: [
        "Eksigo is English listening practice for Mac, Windows and iPhone. The apps are free; only Eksigo AI, an optional service, has a paid plan. Their source code is open under the GNU Affero General Public License 3.0, on GitHub. Podcasts are made by their publishers; Eksigo is not affiliated with them and isn't responsible for their content.",
      ],
    },
    { h: "2. Your audio", p: ["Only add audio and video you have the right to use. Files you add stay on your computer."] },
    { h: "3. Accounts", p: ["An account is optional. It's used for sync and for Eksigo AI. Keep your sign-in to yourself."] },
    {
      h: "4. AI",
      p: [
        "AI answers are generated automatically and can be wrong: use them as a learning aid, not an authority. When you use ChatGPT, OpenAI's terms and your own ChatGPT plan apply, and we don't charge for it. What each AI receives is in the [privacy policy](/privacy.html).",
      ],
    },
    {
      h: "5. Eksigo AI",
      p: [
        "Eksigo AI is our own AI service, for people who don't use ChatGPT. It only helps with English. It isn't offered in every country. There is a small free trial, once per account, that needs no card and never turns into a paid plan by itself.",
        "A plan is monthly or yearly:",
        [
          "Price: you see it before you pay, with tax included. If we change our prices, a plan you already have keeps its price.",
          "What you get: an amount of AI each month. The app shows how much you've used and when it starts again. What you don't use isn't carried over, and you're never charged extra.",
          "Renewal: a plan renews by itself, every month or every year, until you cancel. If a payment doesn't go through, the plan stops until it's paid.",
          "Cancelling: at any time, in Settings › AI › Manage plan. The AI works until the end of the time you've paid for.",
          "Refunds: you get all your money back if you ask within 14 days of your first payment, or within 14 days of a yearly plan renewing. Write to support@eksigo.com, or ask [Onelink](https://support.onelink.com/topics/sold-through-link). A full refund ends the plan.",
          "Deleting your account ends the plan at once.",
        ],
        "Plans are sold through Onelink, which belongs to Stripe. It takes the payment, handles the tax and sends your receipts, and [its terms](https://onelink.com/terms) apply to the payment. You must be old enough to make a contract where you live; if you aren't, ask a parent or guardian to buy it.",
        "If we stop Eksigo AI while you have a plan, you get back the part you paid for and can't use.",
      ],
    },
    {
      h: "6. Fair use",
      p: ["Eksigo is for personal learning. Please don't:", ["scrape or overload our server, or access it with automated tools;", "share your account, or use Eksigo AI for anything other than learning English;", "use Eksigo to break anyone else's rights."], "We may suspend accounts that break these rules."],
    },
    { h: "7. Changes", p: ["We keep improving Eksigo and may add, change or remove features."] },
    {
      h: "8. Disclaimer",
      p: [
        "Eksigo is provided \"as is\". As far as the law allows, we don't guarantee it will be uninterrupted or error-free, and we're not liable for indirect losses from using it. The source code also comes with the licence's own disclaimer. Nothing in these terms takes away rights that the law where you live gives you as a consumer, such as the right to cancel or to a refund.",
      ],
    },
    { h: "9. Contact", p: ["Questions about these terms: support@eksigo.com."] },
  ],
};

const termsZh: Doc = {
  title: "使用条款",
  updated: "更新日期：2026 年 12 月 16 日",
  intro: "欢迎使用 Eksigo。使用本 App 即表示你同意以下条款。",
  sections: [
    {
      h: "1. 关于 App",
      p: ["Eksigo 是用于 Mac、Windows 和 iPhone 的英语听力练习 App，免费使用；只有可选的 Eksigo AI 提供付费套餐。源代码以 GNU Affero 通用公共许可证 3.0 在 GitHub 上开源。播客由各自的发布方制作，Eksigo 与发布方没有关联，也不对节目内容负责。"],
    },
    { h: "2. 你的音频", p: ["请只添加你有权使用的音频和视频。你添加的文件会留在你的电脑上。"] },
    { h: "3. 账户", p: ["账户是可选的，用于同步和 Eksigo AI。请勿与他人共用。"] },
    {
      h: "4. AI",
      p: ["AI 的回答由程序自动生成，可能有错，请把它当作学习辅助，而不是权威参考。使用 ChatGPT 时，适用 OpenAI 的条款和你自己的 ChatGPT 套餐，我们不收取任何费用。各个 AI 会收到哪些内容，见[隐私政策](/privacy.html)。"],
    },
    {
      h: "5. Eksigo AI",
      p: [
        "Eksigo AI 是我们自己的 AI 服务，适合不使用 ChatGPT 的人，只用于帮助学习英语。它并非在每个国家或地区都提供。每个账户有一次少量的免费试用，不需要银行卡，也不会自动变成付费套餐。",
        "套餐分为月付和年付：",
        [
          "价格：付款前会显示，已含税。如果我们调整价格，你已有的套餐保持原价。",
          "内容：每个月有一定的 AI 用量。App 会显示已用多少，以及哪天重新开始。没用完的不会累积到下个月，也绝不会额外收费。",
          "续费：套餐每月或每年自动续费，直到你取消。如果付款没有成功，套餐会暂停，直到付清为止。",
          "取消：可以随时在「设置 › AI › 管理套餐」中取消。AI 可以用到已付费的时间结束。",
          "退款：首次付款后 14 天内，或年付套餐续费后 14 天内提出，即可全额退款。请发邮件至 support@eksigo.com，或联系 [Onelink](https://support.onelink.com/topics/sold-through-link)。全额退款后，套餐随即终止。",
          "删除账户后，套餐会立即终止。",
        ],
        "套餐通过 Stripe 旗下的 Onelink 销售，由它收款、处理税费并发送收据，付款适用[它的条款](https://onelink.com/terms)。你需要达到所在地可以签订合同的年龄；如果还没有，请让父母或监护人购买。",
        "如果我们在你的套餐期间停止提供 Eksigo AI，会退还你已付费但无法使用的部分。",
      ],
    },
    { h: "6. 合理使用", p: ["Eksigo 仅供个人学习使用。请勿：", ["抓取或过度请求我们的服务器，或用自动化程序访问它；", "与他人共用账户，或把 Eksigo AI 用于学习英语以外的用途；", "用 Eksigo 侵犯他人的权利。"], "违反这些规则时，我们可能暂停相关账户。"] },
    { h: "7. 变更", p: ["我们会不断改进 Eksigo，可能增加、修改或停止部分功能。"] },
    { h: "8. 免责声明", p: ["Eksigo 按“现状”提供。在法律允许的范围内，我们不保证服务不中断或没有错误，也不对因使用造成的间接损失负责。源代码另适用其许可证中的免责声明。本条款不影响你所在地的法律赋予消费者的权利，例如取消合同或退款的权利。"] },
    { h: "9. 联系我们", p: ["对这些条款有任何疑问，请发邮件至 support@eksigo.com。"] },
  ],
};

const supportEn: Doc = {
  title: "Support",
  intro: "A problem or an idea? We'd like to hear it.",
  sections: [
    {
      h: "Contact us",
      p: [
        "E-mail support@eksigo.com, in English or Chinese. We usually reply within two working days. For a problem, please say whether you're on Mac, Windows or iPhone, which version of Eksigo (Settings › About), and what you were doing.",
        "You can also report a bug on [GitHub](https://github.com/jomojas/eksigo/issues).",
      ],
    },
    {
      h: "Windows says it protected my PC",
      p: ["The installer isn't signed yet, which is common for new apps. Choose More info, then Run anyway."],
    },
    {
      h: "How do I update?",
      p: ["The desktop app checks for new versions by itself and tells you when one is ready to install."],
    },
    {
      h: "How do I delete my account?",
      p: ["See section 10 of the [privacy policy](/privacy.html)."],
    },
    {
      h: "How do I cancel Eksigo AI or get a refund?",
      p: [
        "In the desktop app, go to Settings › AI › Manage plan. You can cancel there, change your card and see your invoices.",
        "For a refund within 14 days of your first payment, or of a yearly plan renewing, write to support@eksigo.com. Please say which e-mail address you paid with, but never send card details.",
      ],
    },
  ],
};

const supportZh: Doc = {
  title: "帮助与联系",
  intro: "遇到问题或有建议？我们很乐意听到。",
  sections: [
    {
      h: "联系我们",
      p: [
        "发邮件至 support@eksigo.com，中文或英文都可以。我们通常在两个工作日内回复。如果是 App 出错，请说明你用的是 Mac、Windows 还是 iPhone，Eksigo 的版本（设置 › 关于），以及当时在做什么。",
        "你也可以在 [GitHub](https://github.com/jomojas/eksigo/issues) 上报告问题。",
      ],
    },
    { h: "Windows 提示“已保护你的电脑”", p: ["安装包还没有签名，新软件常会这样。点「更多信息」，再点「仍要运行」即可。"] },
    { h: "怎么更新？", p: ["桌面 App 会自动检查新版本，准备好后会提示你安装。"] },
    { h: "怎么删除账户？", p: ["见[隐私政策](/privacy.html)第 10 条。"] },
    {
      h: "怎么取消 Eksigo AI 或申请退款？",
      p: [
        "在桌面 App 中，前往「设置 › AI › 管理套餐」，可以在那里取消、更换银行卡和查看账单。",
        "首次付款后 14 天内，或年付套餐续费后 14 天内想退款，请发邮件至 support@eksigo.com，并说明付款时使用的电子邮箱。请不要发送银行卡信息。",
      ],
    },
  ],
};

export const DOCS: Record<DocName, { en: Doc; zh: Doc }> = {
  privacy: { en: privacyEn, zh: privacyZh },
  terms: { en: termsEn, zh: termsZh },
  support: { en: supportEn, zh: supportZh },
};

// Every text of the site. English is the source; the Chinese needs a native reader.
// {0}, {1} are gaps, filled by `t`.

const en = {
  newChat: "New chat",
  chats: "Chats",
  connect: "Connect",
  close: "Close",
  cancel: "Cancel",
  save: "Save",
  retry: "Try again",
  back: "Back",
  copy: "Copy",
  share: "Share",
  copied: "Copied",
  theme: "Theme",
  themeSystem: "System",
  themeLight: "Light",
  themeDark: "Dark",
  toLight: "Light theme",
  toDark: "Dark theme",
  language: "Language",
  hero1: "AI chats and an API for your agents.",
  hero2: "Pay per request from your own channel.",
  hero3: "Withdraw unspent money any time.",
  seeModels: "See models and prices",
  connectToStart: "Connect wallet to start",
  type: "Type a message…",
  mistakes: "AI models can make mistakes. Verify important information.",

  // login
  rulesTitle: "Before you connect",
  rulesSub:
    "Please read and confirm. Without this you can still look at models and prices.",
  rulesNew:
    "Terms and Privacy were updated. Sign in again to continue: read and confirm them below.",
  may: "I may use this service",
  may1: "I am 18 or older.",
  may2: "I am not in, and do not live in, Iran, North Korea, Cuba, Crimea, the Donetsk and Luhansk regions, or another place under comprehensive US sanctions.",
  may3: "I am not on a sanctions list and do not act for anyone who is.",
  may4: "I do not pay from the United States.",
  accept: "I accept the {0} and have read {1}.",
  terms: "Terms",
  privacy: "Privacy",
  rulesEnd:
    "If this is not true, you break the Terms and answer for the consequences yourself.",
  continue: "Continue",
  signSub: "This is a signature, not a payment. It costs nothing.",
  checking: "Opening your account…",
  otherTitle: "This is another wallet",
  otherSub:
    "Every wallet has its own chats and its own money here. Nothing moves between them.",
  thisAccount: "THIS ACCOUNT",
  nowConnected: "Connected in the wallet app now",
  connectIt: "Connect {0}",
  useInstead: "Use {0} instead",
  endedTitle: "Log in again",
  endedText:
    "Your session has ended. Your chats and money are in place. Connect {0} to open them.",
  useOther: "Use another wallet",
  walletLeft: "The site was disconnected in the wallet, so you are logged out.",
  logOut: "Log out",
  everywhere: "Log out on all devices",
  everywhereTitle: "Log out on all devices?",
  everywhereText:
    "Every login to this account ends at once, here too. Your chats and balance stay. API keys go on working: revoke them on the API page.",
  everywhereDone: "You are logged out on all devices.",
  logOutTitle: "Log out?",
  logOutText:
    "This device forgets your chats. Nothing is lost: connect the same wallet and they are back.",

  // chats
  searchChats: "Search chats",
  noChats: "No chats yet",
  noChatsText:
    "Your chats will appear here. They follow your wallet: connect it on any device and they are back.",
  startChat: "Start a new chat",
  nothing: "Nothing found",
  noMatch: "No chat matches “{0}”.",
  today: "Today",
  earlier: "Earlier",
  more: "More",
  rename: "Rename",
  renameTitle: "Rename chat",
  delete: "Delete",
  deleteTitle: "Delete this chat?",
  deleteText:
    "“{0}” will be deleted on all your devices. This cannot be undone.",
  deleteAll: "Delete all my chats",
  deleteAllTitle: "Delete all chats?",
  deleteAllText:
    "All your chats will be deleted on all your devices. This cannot be undone. Your money stays.",

  // talking
  askAnything: "Ask anything, or start with one of these.",
  chip1: "What is krimonai.ton?",
  chip2: "Explain a contract",
  chip3: "Write code",
  chip4: "Translate to Chinese",
  send: "Send",
  stop: "Stop",
  attachSoon: "Files and pictures come later",
  paysWith: "Pays with {0}",
  switchedLow: "Paying with {0} now: there is not enough {1}.",
  about: "≈ {0} · {1} at most",
  onBalance: "{1} balance: {0}",
  nothingYet: "your balance $0.00",
  mayCut:
    "A very long answer may be cut off: the balance will not cover the maximum.",
  tooLow: "Not enough: about {0} needed, your balance is {1}.",
  stopNote:
    "You can stop at any time. You pay for your question and the part written until then.",
  thinking: "Thinking…",
  receiptLine: "{0} tokens · {1}",
  receipt: "receipt",
  stopped: "You stopped this answer.",
  cut: "Answer interrupted.",
  cutPaid: "You paid only for your question and the part you received: {0}.",
  limit: "The answer reached its length limit.",
  nothingCharged: "Nothing was charged.",
  otherModel: "Other model",
  earlierMessages: "Earlier messages",
  addTitle: "Add money to start",
  addText:
    "From $1. You pay only for the requests you send. Withdraw unspent money any time.",
  topUp: "Top up",
  bothTitle: "Pay from both channels?",
  bothText:
    "{0} is not enough for this request alone: about {1} is needed. It can be paid from both channels: first {0} until it is empty, then {2}.",
  bothFirst: "First",
  bothThen: "Then",
  bothYes: "Yes, pay from both",
  bothNo: "No, do not send",
  shortTitle: "Not enough for this request",
  shortText: "About {0} needed.",
  cheaper: "Choose a cheaper model",

  // receipt
  receiptTitle: "Receipt",
  model: "Model",
  yourMessage:
    "Your question and the chat so far (the model reads it all again each time)",
  answer: "Answer",
  tokens: "{0} tokens",
  withOurs: "with our short instruction to the model",
  paidFrom: "Paid from",
  atRate: "1 GRAM = ${0}",
  time: "Time",
  onChain: "On-chain",
  onChainSub: "Settled together with other requests",
  onChainLater:
    "Goes there when about $1 has been spent, or when you take the money back",
  checkChain: "Check in the blockchain",
  settledYes: "Settled",
  settledNo: "Not yet",
  receiptNote: "Prices include network costs and our service fee.",

  // models
  modelsTitle: "Models and prices",
  chooseModel: "Choose a model",
  searchModels: "Search models",
  recent: "Recent",
  allModels: "All models",
  bestChoice: "Best choice",
  cheaperChoice: "Cheaper",
  gptClaudeWant: "I want GPT, Claude and Gemini",
  optional: "optional",
  gptClaudeWhyTitle: "Why GPT, Claude and Gemini check your country",
  gptClaudeWhy1:
    "This is what the makers of GPT, Claude and Gemini require, not our wish: they allow their models only in certain countries.",
  gptClaudeWhy2:
    "For every model we learn the country from your IP address at the moment of each request. With a VPN or proxy, its country counts.",
  gptClaudeWhy3:
    "We do not keep the address, do not pass it on, do not tie it to your wallet and use it for nothing else.",
  gptClaudeWhy4:
    "This choice is kept on this device only; change it in your profile at any time. Open models work either way.",
  gptClaudeTitle: "GPT, Claude and Gemini",
  gptClaudeOn: "Show",
  gptClaudeSub: "Show them in the model list. They check your country",
  gptClaudeOff: "Hide",
  gptClaudeModel: "GPT, Claude or Gemini, on this site only",
  notHere: "Not available in your country",
  context: "{0} context",
  thinks: "reasoning",
  per500: "per 500 tokens",
  perMessage: "per message",
  perPicture: "per picture",
  picturesTitle: "Pictures",
  describePicture: "Describe the picture…",
  thinkingLevel: "How much the model thinks",
  level_none: "No thinking",
  level_minimal: "Minimal",
  level_low: "Light",
  level_medium: "Medium",
  level_high: "Deep",
  level_xhigh: "Deeper",
  level_max: "Maximum",
  pictureShape: "Shape of the picture",
  pictureResolution: "Resolution",
  drawing: "Making the picture…",
  download: "Download",
  copyAnswer: "Copy answer",
  saveByPress:
    "Press and hold the picture (on a computer: right-click), then choose Save image. If there is no such option, copy the picture and paste it into a folder, a chat or an image editor.",
  copyPicture: "Copy picture",
  pictureCopied: "Picture copied",
  pictureAlt: "Picture: {0}",
  pictureElsewhere:
    "The picture can be downloaded on the device where it was made. We do not keep pictures and videos on our server, so that it does not fill up. The company that makes them may keep them under its own rules.",
  receiptPictures: "pictures: {0} · {1}",
  picturesRow: "Pictures",
  pictureCard:
    "Makes a picture from your text, 1024 × 1024. The picture is kept only on your device, not on our server.",
  modelsNote:
    "Price of a typical message: a question and an answer of about 500 tokens each. Each request is paid from your own channel. Withdraw unspent money any time.",
  openModel: "open model",
  input: "Input",
  output: "Output",
  per1m: "per 1M tokens",
  typical: "Typical message",
  typicalSub: "a question and an answer of {0} tokens",
  contextTitle: "Context",
  pages: "≈ {0} pages",
  modelId: "Model ID for the API",
  startWith: "Start chat with this model",
  details: "About this model",
  noModels: "No models now. Try again later.",

  // profile
  profile: "Profile",
  balance: "Balance",
  referrals: "Referral programme",
  referralsSub: "Earn 2% from friends’ payments",
  apiSub: "For Dictator and other agents",
  // before a wallet is connected (Denis, 2026-12-25)
  connectWallet: "Connect wallet",
  guestProfile:
    "Look around without a wallet. Connect it to top up, invite friends and make API keys.",
  guestBalance:
    "Your balance lives in your own payment contract on TON, not with us. Connect a wallet to see it, top it up in USDT or GRAM (1 to 100 USD) and take back whatever you have not spent.",
  guestRef:
    "Connect a wallet to get your personal link, see who joined and what you earned.",
  guestKeys:
    "Connect a wallet to create API keys and to see the ones you already have.",

  // API
  apiText:
    "Programs pay from the same USDT and GRAM balance as this site, by the same rules. There are no other limits.",
  keys: "API keys",
  keyName: "Key name, e.g. Dictator",
  create: "Create",
  noKeys: "No keys yet. Make one for each program, so you can revoke it alone.",
  neverUsed: "not used yet",
  usedToday: "used today",
  usedOn: "used on {0}",
  connection: "Connection",
  baseUrl: "Base URL",
  apiType: "API type",
  apiKey: "API key",
  keyOnce:
    "The key itself is shown once, when you create it. The names of the models are under “Models and prices”.",
  dictator:
    "Dictator → Providers → Custom (OpenAI-compatible) → paste. Errors show there in plain words.",
  newKey: "Your new key: {0}",
  copyNow: "Copy it now.",
  copyNowText:
    "We show the full key only once. Anyone who has it can spend your balance here.",
  copyAll: "Copy key and connection data",
  done: "Done",
  renameKey: "Rename key",
  revoke: "Revoke",
  revokeTitle: "Revoke “{0}”?",
  revokeText:
    "Programs that use this key stop working at once. Your money and other keys are not touched.",

  // referrals
  refInvite:
    "AI chat and an API for your AI agents. You pay from your TON wallet, only for what you use. Whatever you have not spent you can always take back to your wallet.",
  refText:
    "Invite people with your link. From every AI request they make you get {0}, sent straight to your wallet by the contract. Nothing to withdraw.",
  invited: "Invited",
  active30: "Active, 30 days",
  paidYou: "Paid to you, {0}",
  refNote: "Payouts arrive with the note “Referral income from krimonai.ton”.",
  ref1: "Share the link.",
  ref1Text: "It counts for people who have never added money here.",
  ref2: "A friend connects a wallet",
  ref2Text:
    "and adds money. The link is then written into the friend’s contract.",
  ref3: "You get {0}",
  ref3Text: "in USDT or GRAM each time their payments are settled.",
  refLarge: "Run a big channel?",
  refLargeText: "Get 4% instead of 2%. Write in Telegram to",

  // balance
  paysNow: "PAYS FOR AI",
  payHint: "Tap a coin to pay with it.",
  addMoney: "Add money",
  add: "Add {0}",
  payTitle: "Your wallet will now show",
  payMoney: "goes to your balance. It lies in your own contract, not with us.",
  payGram:
    "= {0} to your balance in your own contract + 0.05 GRAM of network reserve. The reserve comes back with your unspent money.",
  payContract: "New contract",
  payContractText: "is your balance. A new one is made each time you open it.",
  payGas:
    "is for the network. About 0.15 comes back at once, the rest with your unspent money. The fee itself is under 0.01.",
  payComment:
    "The payment carries the words “Balance top-up krimonai.ton”. Everybody can see them in the blockchain.",
  openWallet: "Open wallet",
  inWallet: "In your wallet",
  inBalance: "Balance, in your {0} contract",
  custom: "Custom",
  amountIn: "Amount in {0}",
  range: "≈ {0} · from $1 to $100",
  openGram:
    "Network fee ≈ 0.004 GRAM. Another 0.05 GRAM stay as a network reserve and come back with your unspent money.",
  openUsdt:
    "One confirmation in the wallet. It needs about 0.3 GRAM for the network; most of it comes back.",
  topGram: "Network fee ≈ 0.004 GRAM.",
  topUsdt:
    "The wallet shows 0.2 GRAM for the network; almost all of it comes back.",
  paygTitle: "Real pay-as-you-go.",
  paygText:
    "Your money stays in your own contract, not with us. Each request takes only its price: the model, network costs and our fee. Withdraw unspent money any time.",
  step2: "Send {0} once more",
  step2Text:
    "Your balance is open, but the USDT did not arrive. Look into your wallet: if it sent nothing, confirm again.",
  confirmIn: "Confirm in your wallet, then come back here.",
  opening: "Opening… usually under a minute",
  adding: "On the way… usually under a minute",
  canClose:
    "You can close this page. The money will be here when you come back.",
  arrived: "{0} added.",
  notArrived:
    "The network has not shown your payment of {0}. Look into your wallet: if it sent nothing, try again.",
  withdrawAll: "Return to wallet",
  withdrawCoin: "Return {0} to wallet",
  withdrawTitle: "Return unspent {0}?",
  withdrawText:
    "All of it goes to your wallet, usually in under a minute. No fee. You can add money again any time.",
  ways: "Two ways to get your money back",
  waysNormal:
    "One tap, usually under a minute, no fee: the closing gas is already in the price of your requests. Our service does everything.",
  waysExit:
    "A spare way, if our service does not answer. You deal with your contract directly: one confirmation in the wallet, a 24-hour wait and a network fee of about 0.005 GRAM, which you pay once more yourself. If the service is still silent after that, one more confirmation.",
  leaving: "Returning to your wallet…",
  returned: "{0} returned to your wallet.",
  seeContract: "See the contract",
  slow: "This takes longer than usual.",
  slowText:
    "Your money is safe in your contract. If this lasts, you can take it without us.",
  reserve: "Network reserve",
  reserveNote: "+ ≈ 0.05 GRAM network reserve, back with your money",
  withdrawingSelf: "Returning",
  ready: "Ready",
  readyIn: "{0} left",
  hours: "{0} h {1} min",
  noGram: "Your wallet has too little GRAM.",
  noGramText:
    "The network fee is paid in GRAM: about {0} are needed for a moment, most of it comes back. Send some GRAM to your wallet and return here.",
  noCoins: "Your wallet has only {0}.",
  history: "Payment history",
  historySub: "A receipt for every request",
  historyNone: "No payments yet",
  historyNoneText: "Every answer you pay for leaves a receipt here.",
  older: "Earlier receipts",
  from: "Asked from",
  fromSite: "This site",
  revokedKey: "a revoked key",

  // without the service
  exit: "Return without the service",
  exitIntro:
    "Use this only if the normal return does not work. It does not need our server. Here you pay the closing gas yourself, once more: for the normal return it is already in the price of your requests.",
  exit1: "Confirm in your wallet.",
  exit1Text:
    "Once, also for both coins together. Nothing can be added to this balance any more.",
  exit2: "Wait 24 hours.",
  exit2Text:
    "The service may collect payment for requests already answered; nothing else.",
  exit3: "The money comes by itself.",
  exit3Text:
    "If our service is not working, press “Get my money” and confirm once more. All steps together cost about 0.005 GRAM.",
  exit4: "USDT only:",
  exit4Text:
    "about 0.05 GRAM of network reserve follows by itself, or after 24 hours more if the service is not working.",
  exitWords: "When this site does not open either",
  exitWordsText:
    "The contract listens to your wallet directly. Keep these steps somewhere:",
  exitWords1:
    "From the same wallet, send 0.02 GRAM to the address of your contract with the comment {0}, exactly so and not encrypted.",
  exitWords2: "Wait 24 hours.",
  exitWords3:
    "Send the same comment again: with 0.02 GRAM if the balance is in GRAM, with 0.2 GRAM if it is in USDT. Almost all of it comes back with your money. Then send nothing more to this address.",
  exitStart: "Start the return",
  exitNormal: "Try the normal return instead",
  exitStartAll: "Return both coins",
  exitGetAll: "Get everything",
  exitItself:
    "The time is up. The service is sending the money now, it usually takes a minute.",
  seePayout: "See the transaction",
  askBack: "Your money back from krimonai.ton:",
  askBackText: "{0}. It comes to this same wallet.",
  askGas: "is for the network. Almost all of it comes back with the money.",
  askWhy:
    "The wallet shows this as a transfer to your contract, without these words: inside is a command to the contract.",
  goingBack: "Going back to your wallet",
  anyMinute: "any minute",
  pastReturns: "Past returns: {0}",
  exitAuto: "Nothing to press: the service will send the money itself.",
  exitReserveAuto:
    "The money is paid. The network reserve, about 0.05 GRAM, follows by itself within minutes.",
  exitGet: "Get my money",
  exitGetUsdt:
    "The wallet shows 0.2 GRAM for the network; almost all of it comes back.",
  exitReserve: "Take back the reserve",
  exitReserveText:
    "Your money is paid out. The contract kept a little GRAM for network fees; it is yours too. If the service works, it returns the reserve by itself.",
  exitAgain: "Send the money again",
  exitAgainText:
    "A transfer to your wallet came back to the contract. Send it once more.",
  exitGone: "This contract is empty and closed. Everything has been paid out.",
  exitOwed:
    "The contract holds {0}. Of this, {1} pays for answers you already have; the service has not collected it yet.",
  exitUnread: "The contract could not be read. We try again by ourselves.",
  exitSent: "Sent. Waiting for the network…",
  exitReads:
    "This page reads the contract through TON Center, a public service. It sees your IP address and the contract’s address.",
  exitUnknown:
    "This device does not know your contracts. Paste the contract’s address: your wallet’s history shows it where you sent the money.",
  exitAddress: "Address of the contract",
  exitShow: "Show",
  exitWrong: "This is not a TON address.",

  // trouble
  offline: "You are offline.",
  offlineText: "Messages will work again when the connection is back.",
  down: "Service unreachable.",
  downText:
    "Your money is safe in your channel contract. We try again by ourselves.",
  e_wallet_not_accepted: "This wallet cannot be used here.",
  e_region_not_supported:
    "KrimonAi is not available for your IP address. If you are not in a restricted region, turn off your VPN or proxy and try again. You can always withdraw your money.",
  e_payments_not_supported:
    "KrimonAi does not accept payments from the United States. You can still read your chats and withdraw your money.",
  e_terms_required: "Terms and Privacy were updated. Sign in again to continue.",
  e_channel_required: "There is no money here yet.",
  e_insufficient_balance: "Not enough money for this request.",
  e_both_channels_needed:
    "The main channel is not enough for this request. Send it again to choose.",
  e_gram_rate_unavailable:
    "The GRAM rate is not available now. Your money is safe. Try again in a few minutes or pay with USDT.",
  e_payments_paused:
    "Payments are delayed on the TON network. Your money is safe. Try again in a few minutes.",
  e_payments_unavailable: "Payments do not work now.",
  e_context_length_exceeded:
    "Too long for this model. Shorten the message, start a new chat or choose a model that reads longer texts.",
  e_content_refused:
    "This request breaks our content rules. Nothing was generated.",
  e_too_many_answers:
    "You already have many answers running at once. Wait until one of them ends.",
  e_service_full:
    "Too many people are asking right now. Try again in a minute.",
  e_upstream_unavailable: "{0} does not answer now.",
  e_upstream_error: "{0} did not answer properly.",
  e_model_not_found: "This model is no longer here. Choose another one.",
  e_wrong_model_kind:
    "This model makes pictures, not text, or the other way round. Choose another model.",
  e_model_not_in_your_country:
    "The makers of GPT, Claude and Gemini do not allow this model where you are now (by your IP address). This is their requirement, not ours. You were not charged. Choose another model.",
  e_chat_busy:
    "This chat is getting an answer right now. Wait for it or stop it.",
  e_too_many_requests: "Too many requests. Try again in a minute.",
  e_login_expired:
    "This login request is too old. Check the clock of your device and connect the wallet again.",
  e_invalid_proof: "The wallet’s signature does not fit. Connect it again.",
  e_wrong_network:
    "The wallet is on another TON network. Switch it and connect again.",
  e_wallet_not_supported: "This wallet version is not supported yet.",
  e_wallet_not_active:
    "This wallet is frozen in the TON network. Unfreeze it with any transaction, then connect again.",
  e_wallet_check_unavailable:
    "We could not check the wallet right now. Try again in a minute.",
  e_no_proof:
    "This wallet did not sign the login. Try again or choose another wallet.",
  e_amount_out_of_range: "The amount must be between $1 and $100.",
  roomLeft: "This balance can take {0} more.",
  e_deposit_cap:
    "One balance takes up to $100 over its life. Withdraw it and add money again to go on.",
  e_channel_exists: "You already have a balance in this coin. Reload the page.",
  e_withdrawing:
    "This balance is returning to your wallet. Wait until it ends.",
  e_not_confirmed:
    "Not confirmed. If you did not confirm in the wallet, nothing was sent.",
  e_odd_contract:
    "The contract that our server offered is not the one this site promises. Nothing was sent. Please try later.",
  e_other_wallet:
    "Another wallet is connected now. Connect the wallet of this account.",
  e_unreachable: "No answer: the service did not respond.",
  e_wallet_reset:
    "The wallet connection in this browser was reset. Press Connect once more.",
  logins: "Your logins",
  loginsSub: "Devices where you are logged in",
  loginsText:
    "Logging out here closes the site on that device. The wallet stays connected to the site: only the wallet itself can disconnect it.",
  thisDevice: "This device",
  someDevice: "Device not named",
  loggedInOn: "Logged in on {0}",
  logOutThere: "Log out",
  loggedOutThere: "Logged out on {0}.",
  e_unknown: "Something broke on our side. Try again.",
};

export type Key = keyof typeof en;
type Texts = Record<Key, string>;

const ru: Texts = {
  newChat: "Новый чат",
  chats: "Чаты",
  connect: "Войти",
  close: "Закрыть",
  cancel: "Отмена",
  save: "Сохранить",
  retry: "Повторить",
  back: "Назад",
  copy: "Копировать",
  share: "Поделиться",
  copied: "Скопировано",
  theme: "Тема",
  themeSystem: "Системная",
  themeLight: "Светлая",
  themeDark: "Тёмная",
  toLight: "Светлая тема",
  toDark: "Тёмная тема",
  language: "Язык",
  hero1: "ИИ-чаты и API для ваших агентов.",
  hero2: "Плата за каждый запрос из вашего канала.",
  hero3: "Неизрасходованное можно забрать в любой момент.",
  seeModels: "Модели и цены",
  connectToStart: "Подключите кошелёк",
  type: "Сообщение…",
  mistakes: "ИИ может ошибаться. Проверяйте важное.",

  rulesTitle: "Перед подключением",
  rulesSub:
    "Прочитайте и подтвердите. Модели и цены можно смотреть и без этого.",
  rulesNew:
    "Условия и политика конфиденциальности обновлены. Войдите снова, чтобы продолжить: прочитайте и подтвердите их ниже.",
  may: "Мне можно пользоваться сервисом",
  may1: "Мне есть 18 лет.",
  may2: "Я не нахожусь и не живу в Иране, Северной Корее, на Кубе, в Крыму, в Донецком и Луганском регионах или в другом месте под полными санкциями США.",
  may3: "Меня нет в санкционных списках, и я не действую за тех, кто в них есть.",
  may4: "Я не плачу из США.",
  accept: "Я принимаю {0} и прочитал(а) раздел «{1}».",
  terms: "Условия",
  privacy: "Конфиденциальность",
  rulesEnd:
    "Если это неправда, вы нарушаете Условия и сами отвечаете за последствия.",
  continue: "Продолжить",
  signSub: "Это подпись, а не платёж. Она ничего не стоит.",
  checking: "Открываем ваш аккаунт…",
  otherTitle: "Это другой кошелёк",
  otherSub:
    "У каждого кошелька здесь свои чаты и свои деньги. Между ними ничего не переходит.",
  thisAccount: "ЭТОТ АККАУНТ",
  nowConnected: "Сейчас подключён в кошельке",
  connectIt: "Подключить {0}",
  useInstead: "Войти с {0}",
  endedTitle: "Войдите снова",
  endedText:
    "Сессия закончилась. Чаты и деньги на месте. Подключите {0}, чтобы открыть их.",
  useOther: "Другой кошелёк",
  walletLeft: "Сайт отключён в кошельке, поэтому вы вышли из аккаунта.",
  logOut: "Выйти",
  everywhere: "Выйти на всех устройствах",
  everywhereTitle: "Выйти на всех устройствах?",
  everywhereText:
    "Все входы в этот аккаунт сразу завершатся, и здесь тоже. Чаты и баланс останутся. API-ключи продолжат работать: отозвать их можно на странице API.",
  everywhereDone: "Вы вышли на всех устройствах.",
  logOutTitle: "Выйти?",
  logOutText:
    "Это устройство забудет ваши чаты. Ничего не пропадёт: подключите тот же кошелёк, и они вернутся.",

  searchChats: "Поиск по чатам",
  noChats: "Чатов пока нет",
  noChatsText:
    "Здесь появятся ваши чаты. Они привязаны к кошельку: подключите его на любом устройстве, и они вернутся.",
  startChat: "Начать чат",
  nothing: "Ничего не найдено",
  noMatch: "Нет чатов по запросу «{0}».",
  today: "Сегодня",
  earlier: "Раньше",
  more: "Ещё",
  rename: "Переименовать",
  renameTitle: "Название чата",
  delete: "Удалить",
  deleteTitle: "Удалить чат?",
  deleteText:
    "«{0}» удалится на всех ваших устройствах. Вернуть его будет нельзя.",
  deleteAll: "Удалить все мои чаты",
  deleteAllTitle: "Удалить все чаты?",
  deleteAllText:
    "Все чаты удалятся на всех ваших устройствах. Вернуть их будет нельзя. Деньги останутся.",

  askAnything: "Спросите что угодно или начните с готового.",
  chip1: "Что такое krimonai.ton?",
  chip2: "Объясни контракт",
  chip3: "Напиши код",
  chip4: "Переведи на китайский",
  send: "Отправить",
  stop: "Остановить",
  attachSoon: "Файлы и картинки появятся позже",
  paysWith: "Оплата в {0}",
  switchedLow: "Оплата теперь в {0}: {1} не хватает.",
  about: "≈ {0} · максимум {1}",
  onBalance: "на балансе {1}: {0}",
  nothingYet: "на балансе $0.00",
  mayCut:
    "Очень длинный ответ может оборваться: на максимум баланса не хватит.",
  tooLow: "Не хватает: нужно около {0}, на балансе {1}.",
  stopNote:
    "Остановить можно в любой момент. Вы платите за вопрос и за уже написанную часть.",
  thinking: "Думает…",
  receiptLine: "токены: {0} · {1}",
  receipt: "чек",
  stopped: "Вы остановили ответ.",
  cut: "Ответ прервался.",
  cutPaid: "Вы заплатили только за вопрос и полученную часть: {0}.",
  limit: "Ответ дошёл до предела длины.",
  nothingCharged: "Деньги не списаны.",
  otherModel: "Другая модель",
  earlierMessages: "Более ранние сообщения",
  addTitle: "Пополните баланс, чтобы начать",
  addText:
    "От $1. Вы платите только за отправленные запросы. Неизрасходованное можно забрать в любой момент.",
  topUp: "Пополнить",
  bothTitle: "Оплатить из обоих каналов?",
  bothText:
    "Одного {0} на этот запрос не хватит: нужно около {1}. Можно оплатить из обоих каналов: сначала {0}, пока он не опустеет, затем {2}.",
  bothFirst: "Сначала",
  bothThen: "Затем",
  bothYes: "Да, из обоих",
  bothNo: "Нет, не отправлять",
  shortTitle: "Не хватает на этот запрос",
  shortText: "Нужно около {0}.",
  cheaper: "Выбрать модель дешевле",

  receiptTitle: "Чек",
  model: "Модель",
  yourMessage:
    "Ваш вопрос и вся переписка до него (модель перечитывает её каждый раз)",
  answer: "Ответ",
  tokens: "токены: {0}",
  withOurs: "вместе с нашей короткой инструкцией для модели",
  paidFrom: "Оплачено из",
  atRate: "1 GRAM = ${0}",
  time: "Время",
  onChain: "В блокчейне",
  onChainSub: "Рассчитано вместе с другими запросами",
  onChainLater:
    "Попадёт туда, когда наберётся около $1 или когда вы вернёте деньги",
  checkChain: "Проверить в блокчейне",
  settledYes: "Записано",
  settledNo: "Ещё нет",
  receiptNote: "В ценах учтены расходы сети и наша комиссия.",

  modelsTitle: "Модели и цены",
  chooseModel: "Выберите модель",
  searchModels: "Поиск моделей",
  recent: "Недавние",
  allModels: "Все модели",
  bestChoice: "Лучший выбор",
  cheaperChoice: "Дешевле",
  gptClaudeWant: "Хочу GPT, Claude и Gemini",
  optional: "необязательно",
  gptClaudeWhyTitle: "Почему GPT, Claude и Gemini проверяют страну",
  gptClaudeWhy1:
    "Это требование создателей GPT, Claude и Gemini, а не наше желание: они разрешают свои модели только в определённых странах.",
  gptClaudeWhy2:
    "Для всех моделей страну мы узнаём по вашему IP-адресу в момент каждого запроса. С VPN или прокси считается их страна.",
  gptClaudeWhy3:
    "Адрес мы не храним, никому не передаём, не связываем с кошельком и ни для чего другого не используем.",
  gptClaudeWhy4:
    "Выбор хранится только на этом устройстве, поменять его можно в профиле в любой момент. Открытые модели работают в любом случае.",
  gptClaudeTitle: "GPT, Claude и Gemini",
  gptClaudeOn: "Показывать",
  gptClaudeSub: "Показывать в списке моделей. Они проверяют страну",
  gptClaudeOff: "Не показывать",
  gptClaudeModel: "GPT, Claude или Gemini, только на сайте",
  notHere: "Недоступно в вашей стране",
  context: "контекст {0}",
  thinks: "рассуждает",
  per500: "за 500 токенов",
  perMessage: "за сообщение",
  perPicture: "за картинку",
  picturesTitle: "Картинки",
  describePicture: "Опишите картинку…",
  thinkingLevel: "Сколько модель думает",
  level_none: "Без раздумий",
  level_minimal: "Минимум",
  level_low: "Немного",
  level_medium: "Средне",
  level_high: "Глубоко",
  level_xhigh: "Очень глубоко",
  level_max: "Максимум",
  pictureShape: "Формат картинки",
  pictureResolution: "Разрешение",
  drawing: "Рисует картинку…",
  download: "Скачать",
  copyAnswer: "Копировать ответ",
  saveByPress:
    "Нажмите на картинку и удерживайте (на компьютере: правой кнопкой), затем выберите «Сохранить изображение». Если такого пункта нет, скопируйте картинку и вставьте её в папку, чат или графический редактор.",
  copyPicture: "Копировать картинку",
  pictureCopied: "Картинка скопирована",
  pictureAlt: "Картинка: {0}",
  pictureElsewhere:
    "Скачать картинку можно на том устройстве, где её сделали. Картинки и видео мы у себя не храним, чтобы не заполнять память сервера. Компания, которая их делает, может хранить их по своим правилам.",
  receiptPictures: "картинки: {0} · {1}",
  picturesRow: "Картинки",
  pictureCard:
    "Рисует картинку по вашему тексту, 1024 × 1024. Картинка хранится только на вашем устройстве, не на нашем сервере.",
  modelsNote:
    "Цена обычного сообщения: вопрос и ответ примерно по 500 токенов. Каждый запрос оплачивается из вашего канала. Неизрасходованное можно забрать в любой момент.",
  openModel: "открытая модель",
  input: "Вход",
  output: "Выход",
  per1m: "за 1 млн токенов",
  typical: "Обычное сообщение",
  typicalSub: "вопрос и ответ по {0} токенов",
  contextTitle: "Контекст",
  pages: "≈ {0} страниц",
  modelId: "ID модели для API",
  startWith: "Начать чат с этой моделью",
  details: "О модели",
  noModels: "Моделей сейчас нет. Попробуйте позже.",

  profile: "Профиль",
  balance: "Баланс",
  referrals: "Реферальная программа",
  referralsSub: "2% с платежей друзей",
  apiSub: "Для Dictator и других агентов",
  // before a wallet is connected (Denis, 2026-12-25)
  connectWallet: "Подключить кошелёк",
  guestProfile:
    "Осмотритесь без кошелька. Подключите его, чтобы пополнить баланс, приглашать друзей и создавать ключи API.",
  guestBalance:
    "Ваш баланс лежит в вашем собственном платёжном контракте в TON, а не у нас. Подключите кошелёк, чтобы увидеть его, пополнить в USDT или GRAM (от 1 до 100 $) и забрать то, что не потратили.",
  guestRef:
    "Подключите кошелёк, чтобы получить личную ссылку, увидеть, кто пришёл и сколько вы заработали.",
  guestKeys:
    "Подключите кошелёк, чтобы создавать ключи API и видеть уже созданные.",

  // API
  apiText:
    "Программы платят с того же баланса в USDT и GRAM, что и этот сайт, по тем же правилам. Других лимитов нет.",
  keys: "Ключи API",
  keyName: "Имя ключа, например Dictator",
  create: "Создать",
  noKeys:
    "Ключей пока нет. Создайте отдельный для каждой программы, чтобы отзывать их по одному.",
  neverUsed: "ещё не использован",
  usedToday: "использован сегодня",
  usedOn: "использован {0}",
  connection: "Подключение",
  baseUrl: "Адрес (Base URL)",
  apiType: "Тип API",
  apiKey: "Ключ API",
  keyOnce:
    "Сам ключ виден один раз, при создании. Имена моделей — в разделе «Модели и цены».",
  dictator:
    "Dictator → Providers → Custom (OpenAI-compatible) → вставить. Ошибки там видны обычными словами.",
  newKey: "Новый ключ: {0}",
  copyNow: "Скопируйте сейчас.",
  copyNowText:
    "Мы показываем ключ целиком только один раз. Любой, у кого он есть, может тратить ваш баланс.",
  copyAll: "Скопировать ключ и данные",
  done: "Готово",
  renameKey: "Переименовать ключ",
  revoke: "Отозвать",
  revokeTitle: "Отозвать «{0}»?",
  revokeText:
    "Программы с этим ключом сразу перестанут работать. Деньги и другие ключи не затронуты.",

  // referrals
  refInvite:
    "ИИ-чат и API для ваших ИИ-агентов. Оплата из кошелька TON, только за то, чем пользуетесь. Неизрасходованный остаток всегда можно вернуть на кошелёк.",
  refText:
    "Приглашайте людей по своей ссылке. С каждого их запроса к ИИ, вы получаете {0}, контракт сам отправляет их в ваш кошелёк. Выводить ничего не нужно.",
  invited: "Приглашено",
  active30: "Активны за 30 дней",
  paidYou: "Выплачено вам, {0}",
  refNote:
    "Выплаты приходят с пометкой «Реферальный доход сервиса krimonai.ton».",
  ref1: "Поделитесь ссылкой.",
  ref1Text: "Она действует для тех, кто ещё ни разу не пополнял здесь баланс.",
  ref2: "Друг подключает кошелёк",
  ref2Text: "и пополняет баланс. После этого ссылка записана в контракт друга.",
  ref3: "Вы получаете {0}",
  ref3Text: "в USDT или GRAM при каждом расчёте по оплатам друга.",
  refLarge: "Ведёте большой канал?",
  refLargeText: "Получайте 4% вместо 2%. Напишите в Telegram:",

  // balance
  paysNow: "ОПЛАТА ИИ",
  payHint: "Нажмите на монету, чтобы платить ею.",
  addMoney: "Пополнить",
  add: "Внести {0}",
  payTitle: "Сейчас кошелёк покажет",
  payMoney:
    "поступят на ваш баланс. Он лежит в вашем собственном контракте, а не у нас.",
  payGram:
    "= {0} на баланс в вашем собственном контракте + 0.05 GRAM сетевого резерва. Резерв вернётся вместе с остатком.",
  payContract: "Новый контракт",
  payContractText: "— это и есть ваш баланс. Он создаётся при каждом открытии.",
  payGas:
    "нужны для работы сети. Около 0.15 вернётся сразу, остальное — вместе с остатком. Сама комиссия меньше 0.01.",
  payComment:
    "К переводу будет подпись «Пополнение баланса krimonai.ton». В блокчейне её видят все.",
  openWallet: "Открыть кошелёк",
  inWallet: "В вашем кошельке",
  inBalance: "На балансе, в контракте {0}",
  custom: "Своя",
  amountIn: "Сумма в {0}",
  range: "≈ {0} · от $1 до $100",
  openGram:
    "Комиссия сети ≈ 0.004 GRAM. Ещё 0.05 GRAM останутся сетевым резервом и вернутся вместе с остатком.",
  openUsdt:
    "Одно подтверждение в кошельке. Для сети в нём нужно около 0.3 GRAM, большая часть вернётся.",
  topGram: "Комиссия сети ≈ 0.004 GRAM.",
  topUsdt: "Кошелёк покажет 0.2 GRAM для сети, почти всё вернётся.",
  paygTitle: "Оплата только за запросы.",
  paygText:
    "Деньги лежат в вашем собственном контракте, а не у нас. Каждый запрос забирает только свою цену: модель, расходы сети и нашу комиссию. Неизрасходованное можно забрать в любой момент.",
  step2: "Отправьте {0} ещё раз",
  step2Text:
    "Баланс открыт, но USDT не пришли. Проверьте кошелёк: если он их не отправил, подтвердите снова.",
  confirmIn: "Подтвердите в кошельке и вернитесь сюда.",
  opening: "Открывается… обычно меньше минуты",
  adding: "В пути… обычно меньше минуты",
  canClose: "Страницу можно закрыть. Деньги будут здесь, когда вы вернётесь.",
  arrived: "Внесено: {0}.",
  notArrived:
    "Сеть не показала ваш платёж {0}. Проверьте кошелёк: если он ничего не отправил, попробуйте ещё раз.",
  withdrawAll: "Вернуть в кошелёк",
  withdrawCoin: "Вернуть {0} в кошелёк",
  withdrawTitle: "Вернуть неизрасходованные {0}?",
  withdrawText:
    "Весь остаток придёт в ваш кошелёк, обычно меньше чем за минуту. Без комиссии. Пополнить снова можно в любой момент.",
  ways: "Два способа вернуть деньги",
  waysNormal:
    "Одно нажатие, обычно меньше минуты, без доплаты: газ за закрытие уже входит в цену запросов. Всё делает наш сервис.",
  waysExit:
    "Запасной путь, если наш сервис не отвечает. Вы обращаетесь к своему контракту напрямую: одно подтверждение в кошельке, ожидание 24 часа и комиссия сети около 0.005 GRAM, которую вы платите сами, ещё раз. Если сервис так и не заработает, понадобится ещё одно подтверждение.",
  leaving: "Возвращается в кошелёк…",
  returned: "Вернулось в кошелёк: {0}.",
  seeContract: "Открыть контракт",
  slow: "Это дольше обычного.",
  slowText:
    "Деньги в безопасности в вашем контракте. Если так и будет, их можно забрать без нас.",
  reserve: "Сетевой резерв",
  reserveNote: "+ ≈ 0.05 GRAM сетевой резерв, вернётся вместе с деньгами",
  withdrawingSelf: "Возвращается",
  ready: "Готово",
  readyIn: "Осталось {0}",
  hours: "{0} ч {1} мин",
  noGram: "В кошельке мало GRAM.",
  noGramText:
    "Комиссию сети платят в GRAM: на время нужно около {0}, большая часть вернётся. Пополните кошелёк и вернитесь сюда.",
  noCoins: "В кошельке только {0}.",
  history: "История оплат",
  historySub: "Чек за каждый запрос",
  historyNone: "Оплат пока нет",
  historyNoneText: "Здесь появится чек за каждый оплаченный ответ.",
  older: "Более ранние чеки",
  from: "Откуда запрос",
  fromSite: "Этот сайт",
  revokedKey: "отозванный ключ",

  // without the service
  exit: "Вернуть без сервиса",
  exitIntro:
    "Только если обычный возврат не работает. Наш сервер для этого не нужен. Газ за закрытие здесь вы платите сами, ещё раз: для обычного возврата он уже входит в цену запросов.",
  exit1: "Подтвердите в кошельке.",
  exit1Text:
    "Один раз, даже если возвращаете обе монеты. Пополнить этот баланс больше нельзя.",
  exit2: "Подождите 24 часа.",
  exit2Text:
    "Сервис может забрать оплату за уже полученные ответы и ничего больше.",
  exit3: "Деньги придут сами.",
  exit3Text:
    "Если наш сервис не работает, нажмите «Забрать деньги» и подтвердите ещё раз. Все шаги вместе стоят около 0.005 GRAM.",
  exit4: "Только для USDT:",
  exit4Text:
    "около 0.05 GRAM сетевого резерва вернутся следом, а если сервис не работает — ещё через 24 часа.",
  exitWords: "Если не открывается и этот сайт",
  exitWordsText:
    "Контракт слушает ваш кошелёк напрямую. Сохраните эти шаги у себя:",
  exitWords1:
    "С того же кошелька отправьте 0.02 GRAM на адрес вашего контракта с комментарием {0}: точно так и без шифрования.",
  exitWords2: "Подождите 24 часа.",
  exitWords3:
    "Отправьте тот же комментарий ещё раз: 0.02 GRAM, если баланс в GRAM, или 0.2 GRAM, если баланс в USDT. Почти всё вернётся вместе с деньгами. После этого ничего больше не отправляйте на этот адрес.",
  exitStart: "Начать возврат",
  exitNormal: "Попробовать обычный возврат",
  exitStartAll: "Вернуть обе монеты",
  exitGetAll: "Забрать всё",
  exitItself:
    "Время вышло. Сервис сам отправляет деньги, обычно это занимает минуту.",
  seePayout: "Посмотреть транзакцию",
  askBack: "Возврат ваших денег с krimonai.ton:",
  askBackText: "{0}. Они придут в этот же кошелёк.",
  askGas: "— на работу сети. Почти всё вернётся вместе с деньгами.",
  askWhy:
    "Кошелёк покажет это как перевод на ваш контракт, без этих слов: внутри команда контракту.",
  goingBack: "Возвращается в кошелёк",
  anyMinute: "вот-вот",
  pastReturns: "Прошлые возвраты: {0}",
  exitAuto: "Ничего нажимать не нужно: сервис сам отправит деньги.",
  exitReserveAuto:
    "Деньги выплачены. Сетевой резерв, около 0.05 GRAM, придёт сам в течение нескольких минут.",
  exitGet: "Забрать деньги",
  exitGetUsdt: "Кошелёк покажет 0.2 GRAM для сети, почти всё вернётся.",
  exitReserve: "Забрать резерв",
  exitReserveText:
    "Деньги выплачены. В контракте осталось немного GRAM для комиссий сети, они тоже ваши. Если сервис работает, он вернёт резерв сам.",
  exitAgain: "Отправить деньги ещё раз",
  exitAgainText:
    "Перевод в ваш кошелёк вернулся в контракт. Отправьте его ещё раз.",
  exitGone: "Контракт пуст и закрыт. Всё выплачено.",
  exitOwed:
    "В контракте {0}. Из них {1} — оплата за полученные ответы, сервис её ещё не забрал.",
  exitUnread: "Не удалось прочитать контракт. Мы попробуем ещё раз сами.",
  exitSent: "Отправлено. Ждём сеть…",
  exitReads:
    "Эта страница читает контракт через TON Center, публичный сервис. Он видит ваш IP-адрес и адрес контракта.",
  exitUnknown:
    "Это устройство не знает ваших контрактов. Вставьте адрес контракта: он есть в истории кошелька, там, куда вы отправили деньги.",
  exitAddress: "Адрес контракта",
  exitShow: "Показать",
  exitWrong: "Это не адрес TON.",

  offline: "Нет интернета.",
  offlineText: "Сообщения заработают, когда связь вернётся.",
  down: "Сервис недоступен.",
  downText:
    "Ваши деньги в безопасности в вашем контракте. Мы сами пробуем снова.",
  e_wallet_not_accepted: "Этот кошелёк здесь использовать нельзя.",
  e_region_not_supported:
    "По вашему IP-адресу услуги KrimonAi не предоставляются. Если вы не находитесь в закрытом регионе, отключите VPN или прокси и попробуйте снова. Вывести деньги можно всегда.",
  e_payments_not_supported:
    "KrimonAi не принимает платежи из США. Читать чаты и вернуть свои деньги можно.",
  e_terms_required: "Условия и политика обновлены. Войдите снова, чтобы продолжить.",
  e_channel_required: "Здесь пока нет денег.",
  e_insufficient_balance: "Не хватает денег на этот запрос.",
  e_both_channels_needed:
    "Основного канала на этот запрос не хватает. Отправьте ещё раз, чтобы выбрать.",
  e_gram_rate_unavailable:
    "Курс GRAM сейчас недоступен. Ваши деньги в безопасности. Попробуйте через несколько минут или платите в USDT.",
  e_payments_paused:
    "Платежи в сети TON задерживаются. Ваши деньги в безопасности. Попробуйте через несколько минут.",
  e_payments_unavailable: "Платежи сейчас не работают.",
  e_context_length_exceeded:
    "Слишком длинно для этой модели. Сократите сообщение, начните новый чат или выберите модель, которая читает более длинные тексты.",
  e_content_refused: "Запрос нарушает правила о содержании. Ответа нет.",
  e_too_many_answers:
    "У вас уже идёт много ответов одновременно. Подождите, пока один из них закончится.",
  e_service_full:
    "Сейчас слишком много запросов от всех людей сразу. Попробуйте через минуту.",
  e_upstream_unavailable: "Модель {0} сейчас не отвечает.",
  e_upstream_error: "Модель {0} не дала нормального ответа.",
  e_model_not_found: "Этой модели больше нет. Выберите другую.",
  e_wrong_model_kind:
    "Эта модель рисует картинки, а не пишет текст, или наоборот. Выберите другую модель.",
  e_model_not_in_your_country:
    "Создатели GPT, Claude и Gemini не разрешают эту модель там, где вы сейчас находитесь (по вашему IP-адресу). Это их требование, а не наше. Деньги не списаны. Выберите другую модель.",
  e_chat_busy:
    "В этом чате сейчас пишется ответ. Дождитесь его или остановите.",
  e_too_many_requests: "Слишком много запросов. Попробуйте через минуту.",
  e_login_expired:
    "Запрос на вход устарел. Проверьте часы устройства и подключите кошелёк снова.",
  e_invalid_proof: "Подпись кошелька не подошла. Подключите его снова.",
  e_wrong_network:
    "Кошелёк в другой сети TON. Переключите его и подключите снова.",
  e_wallet_not_supported: "Эта версия кошелька пока не поддерживается.",
  e_wallet_not_active:
    "Этот кошелёк заморожен в сети TON. Разморозьте его любой транзакцией и подключите снова.",
  e_wallet_check_unavailable:
    "Сейчас не удалось проверить кошелёк. Попробуйте через минуту.",
  e_no_proof: "Кошелёк не подписал вход. Попробуйте снова или выберите другой.",
  e_amount_out_of_range: "Сумма должна быть от $1 до $100.",
  roomLeft: "В этот баланс можно добавить ещё {0}.",
  e_deposit_cap:
    "Один баланс за всё время принимает до $100. Выведите его и пополните заново.",
  e_channel_exists: "Баланс в этой монете уже есть. Обновите страницу.",
  e_withdrawing: "Этот баланс возвращается в кошелёк. Дождитесь конца.",
  e_not_confirmed:
    "Не подтверждено. Если вы не подтвердили в кошельке, ничего не отправлено.",
  e_odd_contract:
    "Сервер предложил не тот контракт, который обещает сайт. Ничего не отправлено. Попробуйте позже.",
  e_other_wallet:
    "Сейчас подключён другой кошелёк. Подключите кошелёк этого аккаунта.",
  e_unreachable: "Нет ответа: сервис не отозвался.",
  e_wallet_reset:
    "Подключение кошелька в этом браузере сброшено. Нажмите «Войти» ещё раз.",
  logins: "Ваши входы",
  loginsSub: "Устройства, где вы вошли",
  loginsText:
    "Выход здесь закрывает сайт на том устройстве. Кошелёк останется подключён к сайту: отключить его может только сам кошелёк.",
  thisDevice: "Это устройство",
  someDevice: "Устройство не указано",
  loggedInOn: "Вход {0}",
  logOutThere: "Выйти",
  loggedOutThere: "Вы вышли на устройстве {0}.",
  e_unknown: "У нас что-то сломалось. Попробуйте ещё раз.",
};

const zh: Texts = {
  newChat: "新对话",
  chats: "对话",
  connect: "连接",
  close: "关闭",
  cancel: "取消",
  save: "保存",
  retry: "重试",
  back: "返回",
  copy: "复制",
  share: "分享",
  copied: "已复制",
  theme: "主题",
  themeSystem: "跟随系统",
  themeLight: "浅色",
  themeDark: "深色",
  toLight: "浅色主题",
  toDark: "深色主题",
  language: "语言",
  hero1: "AI 对话，以及为您的智能体准备的 API。",
  hero2: "从您自己的通道按次付费。",
  hero3: "未用完的资金可随时提现。",
  seeModels: "查看模型和价格",
  connectToStart: "连接钱包即可开始",
  type: "输入消息…",
  mistakes: "AI 模型可能出错，请核实重要信息。",

  rulesTitle: "连接之前",
  rulesSub: "请阅读并确认。不确认也可以查看模型和价格。",
  rulesNew: "条款和隐私政策已更新。请重新登录后继续：请在下方阅读并确认。",
  may: "我可以使用本服务",
  may1: "我已年满 18 岁。",
  may2: "我不在也不居住在伊朗、朝鲜、古巴、克里米亚、顿涅茨克和卢甘斯克地区，或其他受美国全面制裁的地区。",
  may3: "我不在制裁名单上，也不代表名单上的任何人行事。",
  may4: "我不从美国付款。",
  accept: "我接受{0}，并已阅读{1}。",
  terms: "条款",
  privacy: "隐私政策",
  rulesEnd: "如情况不实，即违反条款，后果由您自行承担。",
  continue: "继续",
  signSub: "这是签名，不是付款，不收取任何费用。",
  checking: "正在打开您的账户…",
  otherTitle: "这是另一个钱包",
  otherSub: "每个钱包在这里都有自己的对话和资金，彼此互不相通。",
  thisAccount: "当前账户",
  nowConnected: "钱包应用中当前连接",
  connectIt: "连接 {0}",
  useInstead: "改用 {0}",
  endedTitle: "请重新登录",
  endedText: "会话已结束。您的对话和资金都在。连接 {0} 即可打开。",
  useOther: "使用其他钱包",
  walletLeft: "您已在钱包中断开本网站，因此已退出登录。",
  logOut: "退出登录",
  everywhere: "在所有设备上退出",
  everywhereTitle: "在所有设备上退出？",
  everywhereText:
    "此账户的所有登录将立即失效，包括本设备。您的对话和余额会保留。API 密钥仍然有效：可在 API 页面撤销。",
  everywhereDone: "您已在所有设备上退出登录。",
  logOutTitle: "退出登录？",
  logOutText:
    "此设备将清除您的对话。不会丢失任何内容：再次连接同一钱包即可恢复。",

  searchChats: "搜索对话",
  noChats: "还没有对话",
  noChatsText:
    "您的对话会显示在这里。它们跟随您的钱包：在任何设备上连接即可恢复。",
  startChat: "开始新对话",
  nothing: "未找到结果",
  noMatch: "没有与“{0}”匹配的对话。",
  today: "今天",
  earlier: "更早",
  more: "更多",
  rename: "重命名",
  renameTitle: "重命名对话",
  delete: "删除",
  deleteTitle: "删除此对话？",
  deleteText: "“{0}”将从您的所有设备上删除，且无法恢复。",
  deleteAll: "删除我的所有对话",
  deleteAllTitle: "删除所有对话？",
  deleteAllText:
    "所有对话将从您的所有设备上删除，且无法恢复。您的资金不受影响。",

  askAnything: "随便问，或从下面选一个开始。",
  chip1: "krimonai.ton 是什么？",
  chip2: "解释一份合约",
  chip3: "写代码",
  chip4: "翻译成英文",
  send: "发送",
  stop: "停止",
  attachSoon: "文件和图片功能稍后推出",
  paysWith: "使用 {0} 付款",
  switchedLow: "现在使用 {0} 付款：{1} 余额不足。",
  about: "≈ {0} · 最多 {1}",
  onBalance: "{1} 余额：{0}",
  nothingYet: "余额 $0.00",
  mayCut: "很长的回答可能会中断：余额不足以支付最高费用。",
  tooLow: "余额不足：约需 {0}，当前余额 {1}。",
  stopNote: "可随时停止。您只需为问题和已写出的部分付费。",
  thinking: "思考中…",
  receiptLine: "{0} tokens · {1}",
  receipt: "收据",
  stopped: "您停止了此回答。",
  cut: "回答中断。",
  cutPaid: "您只为问题和已收到的部分付费：{0}。",
  limit: "回答已达到长度上限。",
  nothingCharged: "未收取费用。",
  otherModel: "其他模型",
  earlierMessages: "更早的消息",
  addTitle: "充值后即可开始",
  addText: "最低 $1。您只为发送的请求付费，未用完的资金可随时提现。",
  topUp: "充值",
  bothTitle: "从两个通道支付？",
  bothText:
    "仅靠 {0} 不足以支付此请求：约需 {1}。可以由两个通道共同支付：先用 {0} 直到用完，再用 {2}。",
  bothFirst: "先",
  bothThen: "再",
  bothYes: "是，两个都用",
  bothNo: "否，不发送",
  shortTitle: "余额不足以支付此请求",
  shortText: "约需 {0}。",
  cheaper: "选择更便宜的模型",

  receiptTitle: "收据",
  model: "模型",
  yourMessage: "您的问题及之前的整个对话（模型每次都会重新阅读）",
  answer: "回答",
  tokens: "{0} tokens",
  withOurs: "含我们给模型的简短说明",
  paidFrom: "付款来源",
  atRate: "1 GRAM = ${0}",
  time: "时间",
  onChain: "链上",
  onChainSub: "与其他请求一起结算",
  onChainLater: "累计约 $1 或您取回资金时写入",
  checkChain: "在区块链上查看",
  settledYes: "已结算",
  settledNo: "尚未",
  receiptNote: "价格已包含网络成本和服务费。",

  modelsTitle: "模型和价格",
  chooseModel: "选择模型",
  searchModels: "搜索模型",
  recent: "最近使用",
  allModels: "所有模型",
  bestChoice: "最佳选择",
  cheaperChoice: "更便宜",
  gptClaudeWant: "我想使用 GPT、Claude 和 Gemini",
  optional: "可选",
  gptClaudeWhyTitle: "为什么 GPT、Claude 和 Gemini 要检查国家",
  gptClaudeWhy1:
    "这是 GPT、Claude 和 Gemini 开发者的要求，而非我们的意愿：他们只在部分国家提供其模型。",
  gptClaudeWhy2:
    "对所有模型，我们都在每次请求时根据您的 IP 地址判断国家。使用 VPN 或代理时，以其所在国家为准。",
  gptClaudeWhy3: "我们不保存该地址，不转交他人，不与您的钱包关联，也不作他用。",
  gptClaudeWhy4:
    "此选择仅保存在本设备上，可随时在个人资料中更改。开放模型不受影响。",
  gptClaudeTitle: "GPT、Claude 和 Gemini",
  gptClaudeOn: "显示",
  gptClaudeSub: "在模型列表中显示。它们会检查您的国家",
  gptClaudeOff: "隐藏",
  gptClaudeModel: "GPT、Claude 或 Gemini，仅限本网站",
  notHere: "在您所在的国家不可用",
  context: "{0} 上下文",
  thinks: "推理",
  per500: "每 500 tokens",
  perMessage: "每条消息",
  perPicture: "每张图片",
  picturesTitle: "生成图片",
  describePicture: "描述你想要的图片…",
  thinkingLevel: "模型思考的程度",
  level_none: "不思考",
  level_minimal: "极少",
  level_low: "较少",
  level_medium: "适中",
  level_high: "深入",
  level_xhigh: "更深入",
  level_max: "最深",
  pictureShape: "图片比例",
  pictureResolution: "分辨率",
  drawing: "正在生成图片…",
  download: "下载",
  copyAnswer: "复制回答",
  saveByPress:
    "长按图片（电脑上：右键单击），然后选择“保存图片”。如果没有此选项，请复制图片，再粘贴到文件夹、聊天或图片编辑器中。",
  copyPicture: "复制图片",
  pictureCopied: "图片已复制",
  pictureAlt: "图片：{0}",
  pictureElsewhere:
    "图片只能在生成它的设备上下载。我们不在服务器上保存图片和视频，以免占满服务器空间。",
  receiptPictures: "{0} 张图片 · {1}",
  picturesRow: "图片",
  pictureCard:
    "根据你的文字生成一张 1024 × 1024 的图片。图片只保存在你的设备上，不在我们的服务器上。",
  modelsNote:
    "价格为普通消息的费用：提问和回答各约 500 tokens。每次请求从您自己的通道付款，未用完的资金可随时提现。",
  openModel: "开放模型",
  input: "输入",
  output: "输出",
  per1m: "每 100 万 tokens",
  typical: "普通消息",
  typicalSub: "提问和回答各 {0} tokens",
  contextTitle: "上下文",
  pages: "≈ {0} 页",
  modelId: "API 模型 ID",
  startWith: "用此模型开始对话",
  details: "关于此模型",
  noModels: "暂无模型，请稍后再试。",

  profile: "个人资料",
  balance: "余额",
  referrals: "推荐计划",
  referralsSub: "获得好友付款的 2%",
  apiSub: "用于 Dictator 和其他智能体",
  // before a wallet is connected (Denis, 2026-12-25)
  connectWallet: "连接钱包",
  guestProfile: "无需钱包即可先看看。连接钱包后可以充值、邀请朋友并创建 API 密钥。",
  guestBalance:
    "您的余额存放在 TON 上您自己的支付合约中，而不在我们这里。连接钱包即可查看余额，用 USDT 或 GRAM 充值（1 到 100 美元），并取回没花完的部分。",
  guestRef: "连接钱包即可获得您的专属链接，查看谁加入了以及您赚了多少。",
  guestKeys: "连接钱包后即可创建 API 密钥，并查看已有的密钥。",

  // API
  apiText: "程序与本网站使用同一个 USDT 和 GRAM 余额，规则相同。没有其他限制。",
  keys: "API 密钥",
  keyName: "密钥名称，例如 Dictator",
  create: "创建",
  noKeys: "还没有密钥。请为每个程序单独创建，以便单独撤销。",
  neverUsed: "尚未使用",
  usedToday: "今天用过",
  usedOn: "{0} 用过",
  connection: "连接",
  baseUrl: "基础 URL",
  apiType: "API 类型",
  apiKey: "API 密钥",
  keyOnce: "完整密钥只在创建时显示一次。模型名称见“模型与价格”。",
  dictator:
    "Dictator → Providers → Custom (OpenAI-compatible) → 粘贴。错误会在那里以通俗文字显示。",
  newKey: "您的新密钥：{0}",
  copyNow: "请立即复制。",
  copyNowText: "完整密钥只显示一次。任何拥有它的人都可以花费您在这里的余额。",
  copyAll: "复制密钥和连接信息",
  done: "完成",
  renameKey: "重命名密钥",
  revoke: "撤销",
  revokeTitle: "撤销“{0}”？",
  revokeText: "使用此密钥的程序会立即停止工作。您的钱和其他密钥不受影响。",

  // referrals
  refInvite: "AI 聊天，并为你的 AI agent 提供 API。用 TON 钱包付款，用多少付多少。未花完的余额随时可以退回钱包。",
  refText:
    "用您的链接邀请他人。他们每次向 AI 发出请求，您都能获得 {0}，由合约直接发送到您的钱包，无需提现。",
  invited: "已邀请",
  active30: "30 天内活跃",
  paidYou: "已付给您，{0}",
  refNote: "付款会附带备注“krimonai.ton 推荐收益”。",
  ref1: "分享链接。",
  ref1Text: "它对从未在这里充值的人有效。",
  ref2: "朋友连接钱包",
  ref2Text: "并充值。之后链接会写入朋友的合约。",
  ref3: "您获得 {0}",
  ref3Text: "每次结算朋友的付款时，以 USDT 或 GRAM 支付。",
  refLarge: "您运营大型频道？",
  refLargeText: "可获得 4% 而不是 2%。请在 Telegram 联系",

  // balance
  paysNow: "用于支付 AI",
  payHint: "点按币种即可用它付款。",
  addMoney: "充值",
  add: "充入 {0}",
  payTitle: "钱包即将显示",
  payMoney: "会进入您的余额。余额存放在您自己的合约中，而不在我们这里。",
  payGram:
    "= {0} 进入您自己合约中的余额 + 0.05 GRAM 网络储备。储备会与未用完的资金一起退回。",
  payContract: "新合约",
  payContractText: "就是您的余额。每次开通都会创建一个新合约。",
  payGas:
    "用于网络。约 0.15 会立即退回，其余与未用完的资金一起退回。实际费用不到 0.01。",
  payComment: "付款附有“krimonai.ton 余额充值”字样，区块链上人人可见。",
  openWallet: "打开钱包",
  inWallet: "您的钱包里",
  inBalance: "余额（您的 {0} 合约）",
  custom: "自定义",
  amountIn: "{0} 金额",
  range: "≈ {0} · $1 至 $100",
  openGram: "网络费约 0.004 GRAM。另有 0.05 GRAM 作为网络储备，提现时退回。",
  openUsdt:
    "只需在钱包中确认一次。钱包里需要约 0.3 GRAM 用于网络，大部分会退回。",
  topGram: "网络费约 0.004 GRAM。",
  topUsdt: "钱包会显示 0.2 GRAM 的网络费用，几乎全部会退回。",
  paygTitle: "真正的按量付费。",
  paygText:
    "您的钱存放在您自己的合约中，而不在我们这里。每次请求只扣除其价格：模型、网络成本和我们的服务费。未用完的资金可随时提现。",
  step2: "请再次发送 {0}",
  step2Text:
    "余额已开通，但 USDT 没有到账。请查看钱包：如果没有发出，请再确认一次。",
  confirmIn: "请在钱包中确认，然后返回这里。",
  opening: "正在开通…通常不到一分钟",
  adding: "正在到账…通常不到一分钟",
  canClose: "您可以关闭此页面。再次打开时钱就会在这里。",
  arrived: "已充入 {0}。",
  notArrived: "网络上没有看到您的 {0} 付款。请查看钱包：如果没有发出，请重试。",
  withdrawAll: "退回钱包",
  withdrawCoin: "将 {0} 退回钱包",
  withdrawTitle: "退回未用完的 {0}？",
  withdrawText:
    "全部余款会退回您的钱包，通常不到一分钟。不收手续费。您可随时再次充值。",
  ways: "取回资金的两种方式",
  waysNormal:
    "点按一次，通常不到一分钟，无需额外付费：关闭手续费已包含在请求价格中。全部由我们的服务完成。",
  waysExit:
    "备用方式，在我们的服务无响应时使用。您直接操作自己的合约：在钱包中确认一次，等待 24 小时，网络费约 0.005 GRAM，由您另行支付。如果届时服务仍无响应，则需再确认一次。",
  leaving: "正在退回钱包…",
  returned: "{0} 已退回您的钱包。",
  seeContract: "查看合约",
  slow: "这次比平时慢。",
  slowText:
    "您的钱安全地存放在您的合约中。如果一直这样，您可以不经我们自行取回。",
  reserve: "网络储备",
  reserveNote: "+ 约 0.05 GRAM 网络储备，随余额一并退还",
  withdrawingSelf: "退回中",
  ready: "已就绪",
  readyIn: "还剩 {0}",
  hours: "{0} 小时 {1} 分钟",
  noGram: "钱包里的 GRAM 太少。",
  noGramText:
    "网络费用 GRAM 支付：暂时需要约 {0}，大部分会退回。请向钱包转入一些 GRAM，再返回这里。",
  noCoins: "您的钱包里只有 {0}。",
  history: "付款记录",
  historySub: "每次请求都有收据",
  historyNone: "还没有付款",
  historyNoneText: "每个付费回答的收据都会显示在这里。",
  older: "更早的收据",
  from: "请求来源",
  fromSite: "本网站",
  revokedKey: "已撤销的密钥",

  // without the service
  exit: "不经服务退回",
  exitIntro:
    "仅在普通退回无法使用时才用。它不需要我们的服务器。此处的关闭手续费由您另行支付；普通退回的费用已包含在请求价格中。",
  exit1: "在钱包中确认。",
  exit1Text: "只需一次，两种币也可一起退回。之后此余额无法再充值。",
  exit2: "等待 24 小时。",
  exit2Text: "服务只能收取已回答请求的费用，别无其他。",
  exit3: "资金会自动到账。",
  exit3Text:
    "如果我们的服务无法工作，请点按“取回我的钱”并再次确认。所有步骤合计约 0.005 GRAM。",
  exit4: "仅限 USDT：",
  exit4Text:
    "约 0.05 GRAM 的网络储备随后自动退回；如果服务无法工作，则再过 24 小时退回。",
  exitWords: "如果本网站也无法打开",
  exitWordsText: "合约直接听从您的钱包。请保存以下步骤：",
  exitWords1:
    "用同一个钱包向您的合约地址转 0.02 GRAM，并附上备注 {0}：必须完全一致，且不要加密。",
  exitWords2: "等待 24 小时。",
  exitWords3:
    "再次发送相同的备注：GRAM 余额附 0.02 GRAM，USDT 余额附 0.2 GRAM。其中绝大部分会随您的钱一起退回。之后请不要再向该地址转账。",
  exitStart: "开始退回",
  exitNormal: "改试普通退回",
  exitStartAll: "退回两种币",
  exitGetAll: "全部取回",
  exitItself: "时间已到。服务正在自动发送资金，通常需要一分钟。",
  seePayout: "查看交易",
  askBack: "从 krimonai.ton 退回您的资金：",
  askBackText: "{0}。资金会回到同一个钱包。",
  askGas: "用于网络，几乎全部会随资金一起退回。",
  askWhy: "钱包会将其显示为向您合约的转账，不含以上说明：其中是给合约的指令。",
  goingBack: "正在退回钱包",
  anyMinute: "即将到账",
  pastReturns: "过往退回：{0}",
  exitAuto: "无需操作：服务会自动发送资金。",
  exitReserveAuto: "资金已付清。约 0.05 GRAM 的网络储备将在几分钟内自动退回。",
  exitGet: "取回我的钱",
  exitGetUsdt: "钱包会显示 0.2 GRAM 的网络费用，几乎全部会退回。",
  exitReserve: "取回储备",
  exitReserveText:
    "您的钱已付清。合约里留了少量 GRAM 用于网络费，那也是您的。如果服务正常，它会自动退回储备。",
  exitAgain: "重新发送",
  exitAgainText: "转到您钱包的一笔款项退回了合约。请重新发送。",
  exitGone: "此合约已清空并关闭。款项已全部付清。",
  exitOwed: "合约中有 {0}，其中 {1} 是已收到回答的费用，服务尚未收取。",
  exitUnread: "无法读取合约。我们会自动重试。",
  exitSent: "已发送。正在等待网络…",
  exitReads:
    "此页面通过公共服务 TON Center 读取合约。它会看到您的 IP 地址和合约地址。",
  exitUnknown:
    "此设备不知道您的合约。请粘贴合约地址：钱包的交易记录中，您汇款的目标地址就是它。",
  exitAddress: "合约地址",
  exitShow: "显示",
  exitWrong: "这不是 TON 地址。",

  offline: "您已离线。",
  offlineText: "恢复连接后即可继续发送消息。",
  down: "无法连接服务。",
  downText: "您的资金安全地存放在您的通道合约中。我们会自动重试。",
  e_wallet_not_accepted: "此钱包无法在这里使用。",
  e_region_not_supported:
    "KrimonAi 不向您的 IP 地址提供服务。如果您不在受限地区，请关闭 VPN 或代理后重试。您随时可以提取资金。",
  e_payments_not_supported:
    "KrimonAi 不接受来自美国的付款。您仍可阅读聊天记录并提取资金。",
  e_terms_required: "条款和隐私政策已更新。请重新登录后继续。",
  e_channel_required: "这里还没有资金。",
  e_insufficient_balance: "余额不足以支付此请求。",
  e_both_channels_needed: "主要通道不足以支付此请求。请再次发送以选择。",
  e_gram_rate_unavailable:
    "目前无法获取 GRAM 汇率。您的资金是安全的。请几分钟后重试，或使用 USDT。",
  e_payments_paused:
    "TON 网络上的付款出现延迟。您的资金是安全的。请几分钟后重试。",
  e_payments_unavailable: "目前无法付款。",
  e_context_length_exceeded:
    "内容对该模型来说太长。请缩短消息、开始新对话，或选择能阅读更长文本的模型。",
  e_content_refused: "该请求违反内容规则，未生成任何内容。",
  e_too_many_answers: "您已有多个回答正在同时进行。请等待其中一个结束。",
  e_service_full: "目前使用人数过多。请一分钟后重试。",
  e_upstream_unavailable: "{0} 暂时没有响应。",
  e_upstream_error: "{0} 未能正常回答。",
  e_model_not_found: "该模型已下线，请选择其他模型。",
  e_wrong_model_kind: "该模型生成图片而不是文字（或相反），请选择其他模型。",
  e_model_not_in_your_country:
    "GPT、Claude 和 Gemini 的开发者不允许在您当前所在地（根据您的 IP 地址）使用此模型。这是他们的要求，而非我们的。未扣费。请选择其他模型。",
  e_chat_busy: "此对话正在生成回答。请等待完成或将其停止。",
  e_too_many_requests: "请求过多。请一分钟后重试。",
  e_login_expired: "登录请求已过期。请检查设备时间并重新连接钱包。",
  e_invalid_proof: "钱包签名不匹配，请重新连接。",
  e_wrong_network: "钱包处于另一个 TON 网络。请切换后重新连接。",
  e_wallet_not_supported: "暂不支持此钱包版本。",
  e_wallet_not_active: "此钱包在 TON 网络中已被冻结。请先用任意交易将其解冻，然后重新连接。",
  e_wallet_check_unavailable: "暂时无法检查钱包，请一分钟后重试。",
  e_no_proof: "钱包未签署登录请求。请重试或选择其他钱包。",
  e_amount_out_of_range: "金额必须在 $1 到 $100 之间。",
  roomLeft: "此余额还可充值 {0}。",
  e_deposit_cap: "一个余额累计最多接受 $100。请先提现，再重新充值。",
  e_channel_exists: "您已有此币种的余额。请刷新页面。",
  e_withdrawing: "此余额正在退回钱包。请等待完成。",
  e_not_confirmed: "未确认。如果您没有在钱包中确认，则没有发出任何款项。",
  e_odd_contract:
    "服务器提供的合约与本网站承诺的不一致。没有发出任何款项。请稍后再试。",
  e_other_wallet: "当前连接的是另一个钱包。请连接此账户的钱包。",
  e_unreachable: "服务没有响应。",
  e_wallet_reset: "此浏览器中的钱包连接已重置。请再次点击连接。",
  logins: "你的登录",
  loginsSub: "你已登录的设备",
  loginsText:
    "在这里退出会关闭该设备上的网站。钱包仍与网站保持连接：只有钱包本身才能断开。",
  thisDevice: "此设备",
  someDevice: "未知设备",
  loggedInOn: "登录于 {0}",
  logOutThere: "退出",
  loggedOutThere: "已在 {0} 上退出。",
  e_unknown: "我们这边出了问题。请重试。",
};

export const LANGUAGES = { en: "English", ru: "Русский", zh: "中文" } as const;
export type Language = keyof typeof LANGUAGES;
export const TEXTS: Record<Language, Texts> = { en, ru, zh };

export const isLanguage = (l: unknown): l is Language =>
  typeof l === "string" && l in LANGUAGES;

export function fill(text: string, gaps: (string | number)[]): string {
  return text.replace(/\{(\d)\}/g, (whole, n) =>
    String(gaps[Number(n)] ?? whole),
  );
}

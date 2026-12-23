# Return by words: get your money out without our site or servers

**EN** · [RU](#по-русски) · [ZH](#中文)

Your money is in a small contract of your own (your payment channel). The contract answers to your wallet, not to our server. If the site, the gateway and we are all gone, you can still take the rest of your balance back, from any wallet app, in two messages and a wait of 24 hours.

This page follows the contract's code (`contracts/contracts/PaymentChannel.tolk`) and its specification ([`contracts-spec.md`](contracts-spec.md), the section on words instead of a code).

## What you need

- **The same wallet** that opened the channel. The contract accepts the words from its owner only. A message from any other wallet is refused.
- **The address of your channel contract.** It is the address you sent the money to when you opened the channel. Find it in your wallet's history, or in a TON explorer: open your wallet's address and look for the first payment to a new contract.
- A little GRAM in that wallet for the two messages: 0.02 GRAM for the first, 0.02 GRAM (balance in GRAM) or 0.2 GRAM (balance in USDT) for the second. Most of it comes back.

## Steps

1. **Start the return.** From your wallet, send **0.02 GRAM** to the channel address. In the comment field write exactly `Return krimonai.ton`: same letters, same capitals, one space, no dot, **not encrypted**. Any other text is refused.
2. **Wait 24 hours.** The wait starts when the first message is processed. Messages sent earlier than 24 hours later are refused and do not restart the wait. Top-ups are refused while it waits; a last settlement of what you already spent may still go through.
3. **Finish the return.** After 24 hours, from the same wallet, send the same words again to the same address:
   - **0.02 GRAM** if your balance is in GRAM;
   - **0.2 GRAM** if your balance is in USDT (the contract needs it to send the USDT).

   The contract pays out what is left of your balance to your wallet, and the unused part of the GRAM you sent comes back too.
4. **Check.** Your wallet should show the money. A GRAM channel is destroyed after this step. **Send nothing more to its address**: GRAM sent to a destroyed contract without a bounce is lost.

### A USDT balance

The words do the same two steps. One more step exists, destroying the empty contract and returning its 0.05 GRAM reserve. It cannot be done by words. Our service does it when it is running, and the owner can do it alone after another 24 hours with the "Return without the service" page of the site. You do not need it to get your USDT; leave the 0.05 GRAM if you cannot do it.

## If something does not work

- The wallet app must send the comment as plain text, in the comment field. Some apps hide it behind "message" or "comment"; do not use encryption.
- Check the address letter by letter. The first message to a wrong address is lost for you.
- The second message too early: it is refused, and the 24 hours keep counting from the first one. Wait and send again.
- Your channel is already closed: then your money was returned, check your wallet history.
- The contract is public. You can read its state through any TON explorer or tool and check the time of the first message.

## Why this works

The contract has no admin key, no pause and no way to replace its code. The wait is fixed at 24 hours when the channel opens, and the contract refuses any longer wait. Nobody but you can start or stop your wait.

---

## По-русски

Ваши деньги лежат в маленьком контракте, который принадлежит вам (ваш платёжный канал). Контракт слушает ваш кошелёк, а не наш сервер. Если сайта, шлюза и нас больше нет, вы всё равно можете забрать остаток баланса из любого кошелька: два сообщения и ожидание 24 часа.

Эта страница следует коду контракта (`contracts/contracts/PaymentChannel.tolk`) и описанию в [`contracts-spec.md`](contracts-spec.md).

**Что нужно**

- **Тот же кошелёк**, которым вы открывали канал. Слова принимаются только от владельца контракта. С другого кошелька сообщение отклоняется.
- **Адрес вашего контракта.** Это адрес, куда вы отправляли деньги при открытии канала. Его видно в истории кошелька или в обозревателе TON.
- Немного GRAM на кошельке: 0,02 GRAM на первое сообщение и 0,02 GRAM (баланс в GRAM) или 0,2 GRAM (баланс в USDT) на второе. Большая часть вернётся.

**Шаги**

1. **Начать возврат.** С кошелька отправьте **0,02 GRAM** на адрес контракта. В комментарии напишите ровно `Return krimonai.ton`: те же буквы и заглавные, один пробел, без точки, **без шифрования**. Любой другой текст отклоняется.
2. **Подождите 24 часа.** Отсчёт идёт с первого сообщения. Более раннее повторное сообщение отклоняется и отсчёт не сбрасывает. Пока идёт ожидание, пополнить канал нельзя; уже потраченное сервис ещё может списать.
3. **Завершить возврат.** Через 24 часа с того же кошелька снова отправьте те же слова на тот же адрес: **0,02 GRAM**, если баланс в GRAM, или **0,2 GRAM**, если баланс в USDT.
4. **Проверьте** историю кошелька. Контракт на GRAM после этого уничтожается: **больше ничего на его адрес не отправляйте**, GRAM, отправленные на уничтоженный контракт без возврата, пропадают.

**Баланс в USDT.** Слова делают те же два шага. Ещё один шаг (удалить пустой контракт и вернуть резерв 0,05 GRAM) словами не делается: его делает наш сервис, пока работает, или владелец через страницу «Вернуть без сервиса» ещё через 24 часа. Для возврата USDT он не нужен.

**Почему это работает.** В контракте нет ключа администратора, паузы и способа заменить код. Срок ожидания зафиксирован в 24 часа при открытии канала, и контракт не принимает больший. Запустить или остановить ваше ожидание может только владелец.

---

## 中文

您的钱放在一个属于您自己的小合约（支付通道）里。合约只听从您的钱包，而不是我们的服务器。即使网站、网关和我们都不在了，您仍然可以用任何钱包应用取回余额：两条消息，加上 24 小时的等待。

本页依据合约代码（`contracts/contracts/PaymentChannel.tolk`）和 [`contracts-spec.md`](contracts-spec.md) 编写。

**您需要**

- **开通通道时用的同一个钱包。** 合约只接受所有者发来的指定文字，其他钱包发来的会被拒绝。
- **通道合约的地址。** 即开通时您转账的地址，可在钱包历史记录或 TON 区块浏览器中找到。
- 钱包里留一点 GRAM：第一条消息 0.02 GRAM，第二条消息 0.02 GRAM（GRAM 余额）或 0.2 GRAM（USDT 余额）。大部分会退回。

**步骤**

1. **开始退款。** 从您的钱包向合约地址发送 **0.02 GRAM**，备注栏必须完全写成 `Return krimonai.ton`：大小写一致，中间一个空格，没有句号，**不要加密**。其他文字都会被拒绝。
2. **等待 24 小时。** 从第一条消息被处理起计时。过早再发会被拒绝，并且不会重新计时。等待期间无法充值；已花费的部分仍可能被结算。
3. **完成退款。** 24 小时后，用同一个钱包向同一地址再发一次相同的文字：GRAM 余额附 **0.02 GRAM**，USDT 余额附 **0.2 GRAM**。
4. **检查** 钱包历史。GRAM 通道在此后会被销毁：**请不要再向该地址转账**，发往已销毁合约且不退回的 GRAM 会丢失。

**USDT 余额。** 这两步相同。还有一步（销毁空合约并退回 0.05 GRAM 储备）无法用文字完成：我们的服务运行时会代办，所有者也可在再过 24 小时后通过网站的“无需服务退款”页面完成。取回 USDT 不需要这一步。

**为什么可行。** 合约没有管理员密钥、没有暂停功能，也无法替换代码。等待时间在通道开通时固定为 24 小时，合约拒绝更长的时间。只有您自己能开始或停止您的等待。

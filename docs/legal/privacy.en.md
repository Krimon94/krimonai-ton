# Privacy Policy

Version 1.2, 23 December 2026

## 1. In short

1.1 Your account is a wallet address. We do not ask for a name, e-mail, phone or documents.

1.2 Your chats are stored encrypted on our server. This is **not** end-to-end encryption: our server handles the text while you use the service.

1.3 Your requests go to the companies that run the AI models. They have their own rules.

1.4 Payments on the TON blockchain are public for good.

1.5 You can delete your chats at any time. We keep at most 100 chats per account, and a chat with no activity for 90 days is deleted automatically (7.1).

1.6 Who is responsible for the data: the author of the service, @krimon ([t.me/krimon](https://t.me/krimon)).

## 2. What we store

2.1 What we store, why and for how long:

| Data | Why | How long |
|---|---|---|
| Wallet address, date of the first login, last login | This is your account | As long as the account exists and you have access to it as its full owner |
| Language | To show the site in your language | With the account |
| Login sessions: only a hash of the token, start and end time, and the kind of device and app, such as "iPhone · Telegram" (no address, no model, no browser version) | To keep you logged in, and to show your logins in the profile so you can end one of them or all | 30 days or until you log out; expired ones are erased at a later login |
| Chats: titles and messages (pictures are not here: they stay only on your device) | To show them on all your devices | Until you delete them; at most 100 chats per account; a chat with no activity for 90 days is deleted automatically |
| Which version of the Terms you accepted, and when | To prove the agreement | As long as the account exists |
| Receipts: time, model, number of tokens, price, channel | To show what you paid for, to settle charges | As long as the account exists |
| Channel addresses and signed charges | To take payment and return the rest | Addresses for good, so that none is used twice; charges as long as the account exists |
| API keys: name, hash of the key, last use | To let your programs in | Until you revoke them; a revoked key is erased |
| Referral code and who invited you | To pay the referrer | With the account |

2.2 **Encrypted:** chat titles and messages, with a separate key for each account. Pictures are never stored on our server: they stay only on your device.

2.3 **Not encrypted one by one:** wallet address, language, times, sizes, and who wrote a message (you or the model).

2.4 Requests through the API are not saved by us as chats; we keep only a receipt. What the provider does is described in section 6.

## 3. What encryption does and does not give

3.1 If someone steals the database, they cannot read your chats without our master key. But the key is ours, so the encryption does not protect you from us or from someone who takes over the running server. People on our side do not read your chats. There are only two exceptions: we may open a chat to check a complaint about illegal content, and we must when a valid legal demand requires it; then we give out only what we hold. The automatic check before sending still reads each request (see the [Terms](terms.en.md), 6.3).

3.2 Do not send what must stay secret: passwords, recovery phrases, private keys.

## 4. What we do not collect

4.1 No name, e-mail, phone, documents or bank card.

4.2 No advertising or analytics trackers, and no tracking cookies. The site keeps your login and a few settings, such as the language and the choice of GPT and Claude, in the browser's storage, and clears the login when you log out.

4.3 We do not write your IP address to our database or logs. What we use it for is in section 5.

4.4 Our logs do not contain your messages or the answers.

4.5 No profile of you: we do not analyse your chats or guess your views, beliefs, orientation or anything else about you.

## 5. How we use your IP address

Like any server, ours sees the address of your connection. It serves two purposes:

5.1 **To find the country.** Some places are excluded by our [Terms](terms.en.md) (section 2), from the United States we take no payments, and some models are allowed by their makers only in certain countries (Terms 7.7). With each request the server looks the address up in a table in its own memory and gets one answer: allowed, no payments, or refused. The address is not stored, and nobody else receives it for this check.

5.2 **To protect the service from overload.** For up to a minute the server counts requests per address. It keeps no address for this, only a scrambled mark that stops making sense after a restart.

5.3 The table is made from a database of [IP Geolocation by DB-IP](https://db-ip.com) (licence [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)), shortened by us, and from the public registry of networks, [RIPE NCC](https://www.ripe.net). We download both; your address is never sent to them.

5.4 A request that reaches us through the TON network shows us the address of a TON proxy, not yours. Then the country cannot be found, and the request is treated as coming from an unknown place (Terms 2.5). The site, also when you open it through the TON network, talks to our server over an ordinary https address; there we see your own address and find the country as in 5.1.

## 6. Who else receives data

6.1 **Companies that run and route AI models.** They receive your request: the message, the earlier messages of the same chat that the model needs, and attached files. We do not send them your wallet address or your IP address. If you write personal data in a message, they receive it too. Before a request is sent, an AI model at such a company also reads it to check it against the rules in our Terms (6.3); it only answers whether the request breaks them.

6.2 They follow their own rules. Text requests go only through providers that have committed to zero retention and not to train on prompts. This is their commitment, not our guarantee, and we cannot check it. Operational metadata and optional storage follow their separate rules. For closed models (GPT, Claude) and for pictures, video and sound, the rules of their makers apply, and we cannot promise that they do not keep requests, files and results or train on them.

6.3 They may be in other countries, including the United States.

6.4 **Our server provider** keeps the machine on which the service runs. The server is in Canada (Montreal).

6.5 **Your wallet app and the TON Connect bridge** carry the messages between the site and your wallet. They have their own rules and may see your IP address.

6.6 **TON Center,** a public service that reads the TON network. Only the page "Return without the service" asks it directly from your browser. It sees your IP address and the address of your contract.

6.7 **The TON network.** Everyone can see: your wallet address, the address of your channel, what you put in (USDT payments carry the words "Balance top-up krimonai.ton" in the language of the site), each settlement and its split, what was returned, and who invited you. Nobody can delete this. Messages and answers are never written to the blockchain.

6.8 **The state.** We give data to authorities only when the law requires it, and only what is required.

6.9 We do not sell data and do not use your chats to train models.

## 7. Your choices

7.1 **Delete a chat** or **Profile → Delete all my chats.** The chats are erased from the database at once. "Delete all" also destroys their key. A chat is also deleted automatically when it has had no activity for 90 days, and an account keeps at most 100 chats. Receipts and payment records are not deleted this way and stay. Our backup copies of the database are kept for 7 days. `[DECIDE: where backup copies are kept, Denis decides]` A chat that is deleted, by you or automatically, can stay, still encrypted, in a copy for up to 7 days, and is gone from all copies after that.

7.2 **Companies that run models** may still hold copies under their own rules. We cannot delete those.

7.3 **Delete the account.** The account cannot be deleted: it is a wallet on the blockchain. You can log out, on one device or on all of them (Profile → Your logins), and delete all your chats (7.1). Payment records stay.

7.4 **Get a copy of your data, correct it, object, complain.** Write to @krimon ([t.me/krimon](https://t.me/krimon)). To prove that the account is yours, you sign a message with the same wallet. Depending on where you live you may also complain to a data protection authority.

## 8. Age

8.1 The service is for people of 18 and older. If we learn that an account belongs to a younger person, we close it and delete the chats; the money can be withdrawn.

## 9. Changes

9.1 A new version is shown on the site with its date before it applies.

9.2 The English text is the main one.

---

Author: @krimon ([t.me/krimon](https://t.me/krimon))

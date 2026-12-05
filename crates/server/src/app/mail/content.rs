//! Plain-text and HTML messages containing only public links and human-facing text.

use fvoci_model::{ContainerKind, DueReminderKind, is_invisible_or_control};

use super::SecretLink;
use crate::app::language::Language;

/// The text of one message, in one language.
pub(crate) struct Content {
    pub(crate) subject: String,
    pub(crate) plain: String,
    pub(crate) html: String,
    pub(crate) language: Language,
}

impl Content {
    pub(crate) fn reset(link: &SecretLink, language: Language) -> Self {
        let (subject, intro, ending) = match language {
            Language::English => (
                "Reset your fvoci password",
                "Use this link to choose a new password:",
                "This link expires in one hour and can be used once. If you did not ask for it, ignore this message.",
            ),
            Language::Korean => (
                "fvoci 비밀번호 재설정",
                "다음 링크에서 새 비밀번호를 설정하세요:",
                "이 링크는 1시간 동안 한 번만 쓸 수 있습니다. 요청하지 않았다면 이 메일을 무시하세요.",
            ),
        };
        Self::link(subject, intro, ending, link.as_str(), language)
    }

    /// The link that confirms the address of a registration, which signs its person in
    /// as `username`: named, so that who did not sign up sees whose registration it is.
    pub(crate) fn verification(link: &SecretLink, username: &str, language: Language) -> Self {
        let (subject, intro, ending) = match language {
            Language::English => (
                "Confirm your email address for fvoci",
                format!("Use this link to confirm your email address and sign in as {username}:"),
                "This link expires in 24 hours and can be used once. In another browser than the one you signed up in, it asks for the password you chose. If you did not sign up, ignore this message: the sign-up is removed after seven days.",
            ),
            Language::Korean => (
                "fvoci 이메일 주소 확인",
                format!("다음 링크로 이메일 주소를 확인하고 {username}(으)로 로그인하세요:"),
                "이 링크는 24시간 동안 한 번만 쓸 수 있습니다. 가입한 브라우저가 아닌 곳에서 열면 가입할 때 정한 비밀번호를 묻습니다. 가입한 적이 없으면 이 메일을 무시하면 됩니다. 확인하지 않은 가입은 7일 뒤 지워집니다.",
            ),
        };
        Self::link(subject, &intro, ending, link.as_str(), language)
    }

    /// The link that makes the address it is mailed to the address of the account
    /// `username`: named, so that who did not ask sees whose account it is.
    pub(crate) fn email_change(link: &SecretLink, username: &str, language: Language) -> Self {
        let (subject, intro, ending) = match language {
            Language::English => (
                "Confirm your new email address for fvoci",
                format!(
                    "Use this link to make this the email address of the fvoci account {username}:"
                ),
                "This link expires in 24 hours and can be used once. Until it is used, the account keeps the address it has. If you did not ask for this, ignore this message: nothing changes.",
            ),
            Language::Korean => (
                "fvoci 새 이메일 주소 확인",
                format!("다음 링크로 이 주소를 fvoci 계정 {username}의 이메일 주소로 정하세요:"),
                "이 링크는 24시간 동안 한 번만 쓸 수 있습니다. 쓰기 전까지 계정의 주소는 그대로입니다. 요청한 적이 없으면 이 메일을 무시하면 됩니다. 아무것도 바뀌지 않습니다.",
            ),
        };
        Self::link(subject, &intro, ending, link.as_str(), language)
    }

    /// The notice to the address the account `username` had, that it is the account's
    /// no more, with the link that gives the account that address back (`link`), for
    /// a change its owner did not make. It names nothing of the new address: whoever
    /// reads the old mailbox learns that the address changed, not where to.
    pub(crate) fn email_changed(link: &SecretLink, username: &str, language: Language) -> Self {
        let (subject, intro, ending) = match language {
            Language::English => (
                "The email address of your fvoci account was changed",
                format!(
                    "The email address of the fvoci account {username} was changed. This address is no longer the account's: mail for it, a password reset link too, goes to the new address from now on. If you did not change it, somebody else knows the account's password: this link gives the account this address back and signs it out everywhere:"
                ),
                "The link works for seven days and once, and opening it changes nothing until you press the button on its page. If you changed the address yourself, ignore this message.",
            ),
            Language::Korean => (
                "fvoci 계정의 이메일 주소가 바뀌었습니다",
                format!(
                    "fvoci 계정 {username}의 이메일 주소가 바뀌었습니다. 이 주소는 더 이상 계정의 주소가 아닙니다. 비밀번호 재설정 링크를 비롯한 계정의 메일은 이제 새 주소로 갑니다. 직접 바꾸지 않았다면 다른 사람이 계정의 비밀번호를 알고 있는 것입니다. 다음 링크로 계정의 주소를 이 주소로 되돌리고 모든 기기에서 로그아웃하세요:"
                ),
                "이 링크는 7일 동안 한 번만 쓸 수 있고, 링크를 열기만 해서는 아무것도 바뀌지 않습니다. 열린 페이지의 단추를 눌러야 합니다. 직접 바꿨다면 이 메일을 무시하세요.",
            ),
        };
        Self::link(subject, &intro, ending, link.as_str(), language)
    }

    /// The notice to the address the account `username` had until a revert link mailed
    /// to an earlier address was used. It names nothing of the address the account has
    /// now (nor whether the earlier address was restored or cleared), and carries no link.
    pub(crate) fn email_reverted(username: &str, language: Language) -> Self {
        let (subject, said, ending) = match language {
            Language::English => (
                "The email address of your fvoci account was changed back",
                format!(
                    "A link mailed to an earlier address of the fvoci account {username} was used to undo an email change. This address is no longer the account's, the account was signed out everywhere, and its password works no more until it is reset."
                ),
                "If you did not ask for this, whoever reads the account's earlier address did: ask an administrator of your organization, or the operator of the server, for help.",
            ),
            Language::Korean => (
                "fvoci 계정의 이메일 주소 변경이 되돌려졌습니다",
                format!(
                    "예전 주소로 보낸 링크로 fvoci 계정 {username}의 이메일 주소 변경이 되돌려졌습니다. 이 주소는 더 이상 계정의 주소가 아니고, 계정은 모든 기기에서 로그아웃되었으며, 비밀번호는 재설정할 때까지 쓸 수 없습니다."
                ),
                "요청한 적이 없다면 계정의 예전 주소를 읽는 사람이 한 것입니다. 조직의 관리자나 서버 운영자에게 도움을 요청하세요.",
            ),
        };
        let tag = language.tag();
        Self {
            subject: subject.to_owned(),
            plain: format!("{said}\n\n{ending}\n"),
            html: format!(
                "<!doctype html><html lang=\"{tag}\"><body><p>{}</p><p>{}</p></body></html>",
                escape(&said),
                escape(ending)
            ),
            language,
        }
    }

    /// The message of an invitation: it says who invites, to what, and the link.
    ///
    /// The names in `invited` are written by people (a display name, the title of a
    /// workspace or a board): each is made one plain line first ([`one_line`]), so that
    /// none of them breaks the subject into another header, hides behind a control
    /// character, or reads as markup.
    pub(crate) fn invitation(
        link: &str,
        language: Language,
        role: fvoci_model::WorkspaceRole,
        invited: &Invited<'_>,
    ) -> Self {
        let summary = invited.summary(language);
        let intro = match language {
            Language::English => "Use this invitation link to join:",
            Language::Korean => "다음 초대 링크로 참여하세요:",
        };
        let ending = match (language, role) {
            (Language::English, fvoci_model::WorkspaceRole::Guest) => {
                "This link is yours alone: it brings you to one board or wiki and can be used once. It ends when the invitation does. If you were not expecting this invitation, ignore this message."
            }
            (Language::Korean, fvoci_model::WorkspaceRole::Guest) => {
                "이 링크는 받는 분만을 위한 것으로, 보드나 위키 하나에 한 번 들어올 수 있습니다. 초대가 끝나면 함께 끝납니다. 초대를 기다리지 않았다면 이 메일을 무시하세요."
            }
            (
                Language::English,
                fvoci_model::WorkspaceRole::Admin | fvoci_model::WorkspaceRole::Member,
            ) => {
                "You join as a member. The link keeps the expiry it was made with. If you were not expecting this invitation, ignore this message."
            }
            (
                Language::Korean,
                fvoci_model::WorkspaceRole::Admin | fvoci_model::WorkspaceRole::Member,
            ) => {
                "구성원으로 참여하는 링크입니다. 원래 만료일을 유지합니다. 초대를 기다리지 않았다면 이 메일을 무시하세요."
            }
        };
        Self::letter(
            summary.clone(),
            Some(&summary),
            intro,
            ending,
            link,
            language,
        )
    }

    /// A reminder email for an incomplete assigned card due tomorrow (`D-1`) or today
    /// (`D-0`) in a shared organization. Every user-authored title is normalized to one
    /// plain line and HTML-escaped.
    pub(crate) fn due_reminder(
        link: &str,
        language: Language,
        reminder: &DueReminderMail<'_>,
    ) -> Self {
        let title = match (one_line(reminder.card_title, PLACE_LONGEST), language) {
            (title, _) if !title.is_empty() => title,
            (_, Language::Korean) => "제목 없음".to_owned(),
            (_, Language::English) => "Untitled".to_owned(),
        };
        let board = one_line(reminder.board_title, PLACE_LONGEST);
        let due_date = one_line(reminder.due_date, 32);
        let (subject, intro, ending) = match (language, reminder.kind) {
            (Language::Korean, DueReminderKind::DayBefore) => (
                format!("내일 마감: {title}"),
                if board.is_empty() {
                    format!("담당 카드 “{title}”의 마감일({due_date})이 내일입니다.")
                } else {
                    format!("보드 “{board}”의 담당 카드 “{title}” 마감일({due_date})이 내일입니다.")
                },
                "카드에서 진행 상태를 확인하세요. 계정 알림 설정에서 마감 알림을 끌 수 있습니다.",
            ),
            (Language::Korean, DueReminderKind::DueDay) => (
                format!("오늘 마감: {title}"),
                if board.is_empty() {
                    format!("담당 카드 “{title}”의 마감일({due_date})이 오늘입니다.")
                } else {
                    format!("보드 “{board}”의 담당 카드 “{title}” 마감일({due_date})이 오늘입니다.")
                },
                "카드에서 진행 상태를 확인하세요. 계정 알림 설정에서 마감 알림을 끌 수 있습니다.",
            ),
            (Language::English, DueReminderKind::DayBefore) => (
                format!("Due tomorrow: {title}"),
                if board.is_empty() {
                    format!("Your assigned card “{title}” is due tomorrow ({due_date}).")
                } else {
                    format!(
                        "Your assigned card “{title}” on board “{board}” is due tomorrow ({due_date})."
                    )
                },
                "Open the card to check its status. You can turn off due reminders in your notification settings.",
            ),
            (Language::English, DueReminderKind::DueDay) => (
                format!("Due today: {title}"),
                if board.is_empty() {
                    format!("Your assigned card “{title}” is due today ({due_date}).")
                } else {
                    format!(
                        "Your assigned card “{title}” on board “{board}” is due today ({due_date})."
                    )
                },
                "Open the card to check its status. You can turn off due reminders in your notification settings.",
            ),
        };
        Self::letter(
            subject.clone(),
            Some(&subject),
            &intro,
            ending,
            link,
            language,
        )
    }

    fn link(
        subject: &'static str,
        intro: &str,
        ending: &str,
        link: &str,
        language: Language,
    ) -> Self {
        Self::letter(subject.to_owned(), None, intro, ending, link, language)
    }

    /// A message that leads with `lead`, if it has one (what the message is about,
    /// before the link that it brings), then says `intro`, gives `link`, and ends with
    /// `ending`.
    fn letter(
        subject: String,
        lead: Option<&str>,
        intro: &str,
        ending: &str,
        link: &str,
        language: Language,
    ) -> Self {
        let tag = language.tag();
        let safe = escape(link);
        let (plain_lead, html_lead) = match lead {
            Some(lead) => (
                format!("{lead}\n\n"),
                format!("<p><strong>{}</strong></p>", escape(lead)),
            ),
            None => (String::new(), String::new()),
        };
        Self {
            subject,
            plain: format!("{plain_lead}{intro}\n\n{link}\n\n{ending}\n"),
            html: format!(
                "<!doctype html><html lang=\"{tag}\"><body>{html_lead}<p>{}</p><p><a href=\"{safe}\">{safe}</a></p><p>{}</p></body></html>",
                escape(intro),
                escape(ending)
            ),
            language,
        }
    }
}

/// Fields rendered in a due-date reminder email.
#[derive(Debug, Clone, Copy)]
pub(crate) struct DueReminderMail<'a> {
    /// Card title (sanitized before formatting).
    pub(crate) card_title: &'a str,
    /// Board title (sanitized before formatting; omitted when empty).
    pub(crate) board_title: &'a str,
    /// Recipient's local calendar due date (`YYYY-MM-DD`).
    pub(crate) due_date: &'a str,
    /// Reminder stage (`day_before` or `due_day`).
    pub(crate) kind: DueReminderKind,
}

/// What an invitation's message says of who invites and to what, as the page the link
/// opens does (`InvitationPreview`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Invited<'a> {
    /// The name of whoever made the link the message carries.
    pub(crate) inviter: &'a str,
    /// The name of the workspace the link leads into: the organization, to who reads
    /// it. Empty if it was given none.
    pub(crate) organization: &'a str,
    /// For a guest: the board, wiki or course the link leads to.
    pub(crate) place: Option<Place<'a>>,
}

/// The board, wiki or course a guest's link leads to.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Place<'a> {
    pub(crate) kind: fvoci_model::ContainerKind,
    /// Its title. Empty if it has none.
    pub(crate) title: &'a str,
}

/// The longest a name may be in a message, in characters: the name of a person.
const INVITER_LONGEST: usize = 40;
/// The longest the name of an organization or a board may be in a message, in characters.
pub(super) const PLACE_LONGEST: usize = 60;

impl Invited<'_> {
    /// The sentence that says who invites and to what: the subject of the message and
    /// its first line. It names no "workspace": to who is invited it is the organization.
    fn summary(&self, language: Language) -> String {
        let inviter = match (one_line(self.inviter, INVITER_LONGEST), language) {
            (name, _) if !name.is_empty() => name,
            (_, Language::Korean) => "누군가".to_owned(),
            (_, Language::English) => "Someone".to_owned(),
        };
        let organization = match (one_line(self.organization, PLACE_LONGEST), language) {
            (name, _) if !name.is_empty() => name,
            (_, Language::Korean) => "조직".to_owned(),
            (_, Language::English) => "their organization".to_owned(),
        };
        let Some(place) = self.place else {
            return match language {
                Language::Korean => format!("{inviter} 님이 {organization}에 초대했습니다"),
                Language::English => format!("{inviter} invited you to {organization}"),
            };
        };
        let title = match (one_line(place.title, PLACE_LONGEST), language) {
            (title, _) if !title.is_empty() => title,
            (_, Language::Korean) => "제목 없음".to_owned(),
            (_, Language::English) => "Untitled".to_owned(),
        };
        match language {
            Language::Korean => {
                let kind = match place.kind {
                    ContainerKind::Board => "보드",
                    ContainerKind::Wiki => "위키",
                    ContainerKind::Course => "학습 과정",
                    ContainerKind::Diary => "일기",
                    ContainerKind::Trip => "여행 일정",
                };
                format!("{inviter} 님이 {organization}의 {kind} “{title}”에 초대했습니다")
            }
            Language::English => {
                let kind = match place.kind {
                    ContainerKind::Board => "board",
                    ContainerKind::Wiki => "wiki",
                    ContainerKind::Course => "course",
                    ContainerKind::Diary => "diary",
                    ContainerKind::Trip => "trip",
                };
                format!("{inviter} invited you to the {kind} “{title}” of {organization}")
            }
        }
    }
}

/// `name` made one plain line: white space (a line or paragraph break, a tab) and the
/// other control characters become one space, the invisible marks
/// ([`is_invisible_or_control`]: those a display name refuses, with the tag characters) go,
/// the ends are trimmed, and what is longer than `longest`
/// characters is cut with an ellipsis. Empty for a name that had nothing else in it.
pub(super) fn one_line(name: &str, longest: usize) -> String {
    let mut line = String::with_capacity(name.len().min(longest * 4));
    let mut spaced = true;
    for c in name.chars() {
        if c.is_whitespace() || c.is_control() {
            if !spaced {
                line.push(' ');
                spaced = true;
            }
        } else if !is_invisible_or_control(c) {
            line.push(c);
            spaced = false;
        }
    }
    let line = line.trim_end();
    if line.chars().count() <= longest {
        return line.to_owned();
    }
    let kept: String = line.chars().take(longest.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

/// `text` as HTML text or a quoted attribute's value: `& < > "` written as quick-xml
/// writes them, and `'` as `&#39;` where it writes `&apos;`, which HTML 4 lacks and mail
/// readers that render as it did (Outlook's Word engine) show as written. Every `&` it
/// writes starts an escape, so only its own `&apos;` is rewritten.
pub(super) fn escape(text: &str) -> String {
    quick_xml::escape::escape(text).replace("&apos;", "&#39;")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::mail::SecretPage;
    use fvoci_model::{ContainerKind, WorkspaceRole};

    /// The link to `page` of a server at `https://example.test` with `secret`.
    fn secret_link(page: SecretPage, secret: &str) -> SecretLink {
        let server: crate::config::ServerUrl = "https://example.test".parse().expect("a URL");
        SecretLink::new(&server, page, secret)
    }

    #[test]
    fn the_first_language_the_mail_is_written_in_is_taken_or_else_english() {
        for (tags, want) in [
            (&["ko", "en"][..], Language::Korean),
            (&["auto", "ko-KR"][..], Language::Korean),
            (&["ja", "KO"][..], Language::Korean),
            (&["ja", "auto", "EN-gb"][..], Language::English),
            (
                &["ja", "zh-Hans", "", "ko_KR", " ko"][..],
                Language::English,
            ),
            (&["en", "ko"][..], Language::English),
            (&[][..], Language::English),
        ] {
            let choices = tags.iter().map(|tag| Language::written_in(tag));
            assert_eq!(Language::first_of(choices), want, "{tags:?}");
        }
    }

    #[test]
    fn reset_messages_have_both_languages_and_escape_html() {
        for (language, subject) in [
            (Language::English, "Reset your fvoci password"),
            (Language::Korean, "fvoci 비밀번호 재설정"),
        ] {
            let content = Content::reset(
                &secret_link(SecretPage::ResetPassword, "secret\"<&"),
                language,
            );
            assert_eq!(content.subject, subject);
            assert!(
                content
                    .plain
                    .contains("https://example.test/reset-password#")
            );
            assert!(content.html.contains("&quot;&lt;&amp;"));
            assert!(!content.html.contains("secret\"<&"));
        }
    }

    #[test]
    fn verification_messages_have_both_languages_and_name_no_workspace() {
        for (language, subject) in [
            (Language::English, "Confirm your email address for fvoci"),
            (Language::Korean, "fvoci 이메일 주소 확인"),
        ] {
            let content =
                Content::verification(&secret_link(SecretPage::VerifyEmail, "t<"), "a<b", language);
            assert_eq!(content.subject, subject);
            assert!(
                content
                    .plain
                    .contains("https://example.test/verify-email#t<")
            );
            assert!(content.html.contains("#t&lt;"), "{}", content.html);
            assert!(
                content.plain.contains("a<b"),
                "the user name: {}",
                content.plain
            );
            assert!(content.html.contains("a&lt;b"), "escaped: {}", content.html);
            let said = match language {
                Language::English => [
                    "In another browser than the one you signed up in, it asks for the password you chose.",
                    "If you did not sign up, ignore this message",
                ],
                Language::Korean => [
                    "가입한 브라우저가 아닌 곳에서 열면 가입할 때 정한 비밀번호를 묻습니다.",
                    "가입한 적이 없으면 이 메일을 무시하면 됩니다",
                ],
            };
            for sentence in said {
                assert!(content.plain.contains(sentence), "{}", content.plain);
            }
            assert!(
                content
                    .html
                    .contains(&format!("lang=\"{}\"", language.tag()))
            );
            for text in [content.subject.as_str(), &content.plain, &content.html] {
                let text = text.to_lowercase();
                for word in UNSAID {
                    assert!(!text.contains(word), "{language:?}: {word} in {text}");
                }
            }
        }
    }

    #[test]
    fn the_mails_of_a_changed_address_have_both_languages_and_name_no_workspace() {
        for language in [Language::English, Language::Korean] {
            let link = Content::email_change(
                &secret_link(SecretPage::ConfirmEmail, "t<"),
                "a<b",
                language,
            );
            assert!(
                link.plain.contains("https://example.test/confirm-email#t<"),
                "{}",
                link.plain
            );
            assert!(link.html.contains("#t&lt;"), "{}", link.html);
            let notice = Content::email_changed(
                &secret_link(SecretPage::RevertEmail, "r<"),
                "a<b",
                language,
            );
            assert!(
                notice
                    .plain
                    .contains("https://example.test/revert-email#r<"),
                "the link back: {}",
                notice.plain
            );
            assert!(!notice.plain.contains('@'), "no address: {}", notice.plain);
            let reverted = Content::email_reverted("a<b", language);
            assert!(
                !reverted.plain.contains("http"),
                "no link: {}",
                reverted.plain
            );
            assert!(
                !reverted.plain.contains('@'),
                "no address: {}",
                reverted.plain
            );
            for content in [&link, &notice, &reverted] {
                assert!(content.plain.contains("a<b"), "{}", content.plain);
                assert!(content.html.contains("a&lt;b"), "escaped: {}", content.html);
                assert!(
                    content
                        .html
                        .contains(&format!("lang=\"{}\"", language.tag()))
                );
                for text in [content.subject.as_str(), &content.plain, &content.html] {
                    let text = text.to_lowercase();
                    for word in ["workspace", "워크스페이스", "my space", "내 공간"] {
                        assert!(!text.contains(word), "{language:?}: {word} in {text}");
                    }
                }
            }
        }
    }

    /// Words an invitation does not use: until someone has signed up and works with
    /// others, the product does not name the workspace (the organization it may).
    const UNSAID: [&str; 2] = ["workspace", "워크스페이스"];

    /// Who invites and to what, with names as plain as a test can make them.
    const ADA: Invited<'static> = Invited {
        inviter: "Ada",
        organization: "Acme",
        place: None,
    };

    /// Every invitation a test makes: both languages, every role, a link to the
    /// organization and one to each kind of place in it.
    fn invitations_of(invited: &Invited<'_>) -> Vec<(Language, WorkspaceRole, Content)> {
        let mut made = Vec::new();
        for language in [Language::English, Language::Korean] {
            for role in [
                WorkspaceRole::Admin,
                WorkspaceRole::Member,
                WorkspaceRole::Guest,
            ] {
                let places = [None, Some(ContainerKind::Board), Some(ContainerKind::Wiki)]
                    .into_iter()
                    .chain([Some(ContainerKind::Course)]);
                for kind in places {
                    let invited = Invited {
                        place: kind.map(|kind| Place {
                            kind,
                            title: "Roadmap",
                        }),
                        ..*invited
                    };
                    let content = Content::invitation(
                        "https://example.test/invite/t",
                        language,
                        role,
                        &invited,
                    );
                    made.push((language, role, content));
                }
            }
        }
        made
    }

    #[test]
    fn invitations_name_no_workspace_in_either_language() {
        for (language, role, content) in invitations_of(&ADA) {
            for text in [content.subject.as_str(), &content.plain, &content.html] {
                let text = text.to_lowercase();
                for word in UNSAID {
                    assert!(
                        !text.contains(word),
                        "{language:?} {role:?}: {word} in {text}"
                    );
                }
            }
        }
        // Nor does a link to an organization that was given no name.
        let unnamed = Invited {
            inviter: "",
            organization: "",
            place: None,
        };
        for (language, role, content) in invitations_of(&unnamed) {
            let text = format!("{} {} {}", content.subject, content.plain, content.html);
            for word in UNSAID {
                assert!(
                    !text.to_lowercase().contains(word),
                    "{language:?} {role:?}: {word} in {text}"
                );
            }
        }
    }

    #[test]
    fn an_invitation_says_who_invites_and_to_what_in_its_subject_and_its_text() {
        let board = Invited {
            place: Some(Place {
                kind: ContainerKind::Board,
                title: "Roadmap",
            }),
            ..ADA
        };
        let wiki = Invited {
            place: Some(Place {
                kind: ContainerKind::Wiki,
                title: "Handbook",
            }),
            ..ADA
        };
        let course = Invited {
            place: Some(Place {
                kind: ContainerKind::Course,
                title: "Rust 101",
            }),
            ..ADA
        };
        for (language, invited, said) in [
            (Language::English, ADA, "Ada invited you to Acme"),
            (
                Language::English,
                board,
                "Ada invited you to the board “Roadmap” of Acme",
            ),
            (
                Language::English,
                wiki,
                "Ada invited you to the wiki “Handbook” of Acme",
            ),
            (
                Language::English,
                course,
                "Ada invited you to the course “Rust 101” of Acme",
            ),
            (Language::Korean, ADA, "Ada 님이 Acme에 초대했습니다"),
            (
                Language::Korean,
                board,
                "Ada 님이 Acme의 보드 “Roadmap”에 초대했습니다",
            ),
            (
                Language::Korean,
                wiki,
                "Ada 님이 Acme의 위키 “Handbook”에 초대했습니다",
            ),
            (
                Language::Korean,
                course,
                "Ada 님이 Acme의 학습 과정 “Rust 101”에 초대했습니다",
            ),
        ] {
            let content = Content::invitation(
                "https://example.test/invite/t",
                language,
                WorkspaceRole::Member,
                &invited,
            );
            assert_eq!(content.subject, said, "the subject");
            assert!(
                content.plain.starts_with(&format!("{said}\n\n")),
                "the text leads with it: {}",
                content.plain
            );
            assert!(content.plain.contains("https://example.test/invite/t"));
            assert!(content.html.contains(said), "{}", content.html);
            assert!(
                content
                    .html
                    .contains(&format!("lang=\"{}\"", language.tag())),
                "{}",
                content.html
            );
        }
    }

    #[test]
    fn an_invitation_without_names_says_so_without_naming_a_workspace() {
        let unnamed = Invited {
            inviter: " \r\n\t",
            organization: "\u{200B}\u{202E}",
            place: Some(Place {
                kind: ContainerKind::Board,
                title: "",
            }),
        };
        let member = Invited {
            place: None,
            ..unnamed
        };
        for (language, invited, said) in [
            (
                Language::English,
                member,
                "Someone invited you to their organization",
            ),
            (Language::Korean, member, "누군가 님이 조직에 초대했습니다"),
            (
                Language::English,
                unnamed,
                "Someone invited you to the board “Untitled” of their organization",
            ),
            (
                Language::Korean,
                unnamed,
                "누군가 님이 조직의 보드 “제목 없음”에 초대했습니다",
            ),
        ] {
            let content = Content::invitation(
                "https://example.test/invite/t",
                language,
                WorkspaceRole::Member,
                &invited,
            );
            assert_eq!(content.subject, said);
        }
    }

    #[test]
    fn a_title_of_marks_that_show_nothing_is_no_title_and_the_kind_is_named_in_each_language() {
        for (kind, english, korean) in [
            (ContainerKind::Board, "board", "보드"),
            (ContainerKind::Wiki, "wiki", "위키"),
            (ContainerKind::Course, "course", "학습 과정"),
        ] {
            for (title, kept) in [
                // The Hangul filler is a letter that shows nothing: the title is none.
                ("\u{3164}", None),
                ("\u{FFA0}\u{2800}\u{00AD}", None),
                // The Arabic letter mark goes, what is beside it stays.
                ("Plan\u{061C}ning", Some("Planning")),
            ] {
                let invited = Invited {
                    inviter: "Ada",
                    organization: "The Firm",
                    place: Some(Place { kind, title }),
                };
                let subject = |language| {
                    Content::invitation(
                        "https://example.test/invite/t",
                        language,
                        WorkspaceRole::Guest,
                        &invited,
                    )
                    .subject
                };
                assert_eq!(
                    subject(Language::English),
                    format!(
                        "Ada invited you to the {english} “{}” of The Firm",
                        kept.unwrap_or("Untitled")
                    )
                );
                assert_eq!(
                    subject(Language::Korean),
                    format!(
                        "Ada 님이 The Firm의 {korean} “{}”에 초대했습니다",
                        kept.unwrap_or("제목 없음")
                    )
                );
            }
        }
    }

    /// What a person can write as a name, to make a message say what they like.
    const MALLORY: &str =
        "Mallory\r\nBcc: victim@example.test\u{202E}\0 <script>alert(1)</script> & \"co\" 'op'";

    #[test]
    fn the_names_in_an_invitation_are_one_clean_line_and_are_escaped_in_the_html() {
        let hostile = Invited {
            inviter: MALLORY,
            organization: MALLORY,
            place: Some(Place {
                kind: ContainerKind::Board,
                title: MALLORY,
            }),
        };
        for language in [Language::English, Language::Korean] {
            let content = Content::invitation(
                "https://example.test/invite/t",
                language,
                WorkspaceRole::Guest,
                &hostile,
            );
            // A subject is one header: nothing of a name starts another.
            assert!(
                !content.subject.contains(['\r', '\n', '\0', '\u{202E}']),
                "{:?}",
                content.subject
            );
            let lead = content.plain.lines().next().expect("a first line");
            assert_eq!(lead, content.subject, "the lead is the subject, whole");
            assert!(
                !content.plain.contains(['\0', '\u{202E}'])
                    && !content.html.contains(['\0', '\u{202E}']),
                "no control or direction mark reaches the text"
            );
            assert!(
                content
                    .subject
                    .contains("Mallory Bcc: victim@example.test <script>"),
                "the line breaks are spaces, and the words are kept: {:?}",
                content.subject
            );
            // The mail starts no other header from the text either.
            assert!(
                !content.plain.contains('\r'),
                "no carriage return: {:?}",
                content.plain
            );
        }
    }

    #[test]
    fn the_names_in_an_invitation_are_escaped_for_markup_in_the_html_and_not_in_the_text() {
        const MARKUP: &str = "<b>R&D</b> \"co\" 'op'";
        // An apostrophe is `&#39;`, which HTML 4 readers know, and never `&apos;`.
        const IRISH: &str = "O'Brien &apos; Co";
        let invited = Invited {
            inviter: MARKUP,
            organization: IRISH,
            place: Some(Place {
                kind: ContainerKind::Wiki,
                title: MARKUP,
            }),
        };
        for language in [Language::English, Language::Korean] {
            let content = Content::invitation(
                "https://example.test/invite/t",
                language,
                WorkspaceRole::Guest,
                &invited,
            );
            assert!(!content.html.contains("<b>"), "{}", content.html);
            for escaped in [
                "&lt;b&gt;R&amp;D&lt;/b&gt; &quot;co&quot; &#39;op&#39;",
                "O&#39;Brien &amp;apos; Co",
            ] {
                assert!(
                    content.html.contains(escaped),
                    "{escaped}: {}",
                    content.html
                );
            }
            assert!(!content.html.contains("&apos;"), "{}", content.html);
            assert!(content.plain.contains(MARKUP), "{}", content.plain);
            assert!(content.plain.contains(IRISH), "{}", content.plain);
        }
    }

    #[test]
    fn a_name_is_made_one_line_cut_to_its_length() {
        assert_eq!(one_line("  Ada \t\n Lovelace  ", 40), "Ada Lovelace");
        assert_eq!(one_line("a\u{200B}b\u{FEFF}c\u{2066}d", 40), "abcd");
        assert_eq!(one_line("x\u{2028}y\u{2029}z\u{85}w", 40), "x y z w");
        assert_eq!(one_line("\u{200B} \0 \r\n", 40), "");
        assert_eq!(one_line("한국어 이름", 40), "한국어 이름");
        assert_eq!(one_line("abcdef", 6), "abcdef", "as long as it may be");
        assert_eq!(one_line("abcdefg", 6), "abcde…", "one longer is cut");
        assert_eq!(
            one_line("abcd  fgh", 6),
            "abcd…",
            "a space is not left before the dots"
        );
        // What a display name refuses shows nothing here either (a Hangul filler, the
        // Arabic letter mark, a soft hyphen, the blank Braille pattern) and so do the tags.
        assert_eq!(
            one_line("a\u{3164}b\u{061C}c\u{00AD}d\u{2800}e\u{FFA0}f", 40),
            "abcdef"
        );
        assert_eq!(one_line("\u{3164}", 40), "", "a filler alone is no name");
        assert_eq!(
            one_line("flag 🏴\u{E0067}\u{E0062}\u{E007F}", 40),
            "flag 🏴"
        );
        let long = "가".repeat(500);
        assert_eq!(one_line(&long, 40).chars().count(), 40);
        let invited = Invited {
            inviter: &long,
            organization: &long,
            place: None,
        };
        assert!(
            invited.summary(Language::Korean).chars().count() < 120,
            "a subject stays short whatever the names are"
        );
    }

    #[test]
    fn due_reminder_messages_cover_both_languages_kinds_and_escape_markup() {
        let link = "https://example.test/w/ws-1/boards/b-1/-/c-1";
        for (language, kind, expected_prefix) in [
            (Language::Korean, DueReminderKind::DayBefore, "내일 마감:"),
            (Language::Korean, DueReminderKind::DueDay, "오늘 마감:"),
            (
                Language::English,
                DueReminderKind::DayBefore,
                "Due tomorrow:",
            ),
            (Language::English, DueReminderKind::DueDay, "Due today:"),
        ] {
            let content = Content::due_reminder(
                link,
                language,
                &DueReminderMail {
                    card_title: "<b>Ship\r\nRelease</b>",
                    board_title: "R&D <Sprint>",
                    due_date: "2026-05-10",
                    kind,
                },
            );
            assert!(
                content.subject.starts_with(expected_prefix),
                "{}",
                content.subject
            );
            assert!(
                !content.subject.contains('\r') && !content.subject.contains('\n'),
                "subject must be one line: {:?}",
                content.subject
            );
            assert!(content.plain.contains(link), "{}", content.plain);
            assert!(content.plain.contains("2026-05-10"), "{}", content.plain);
            assert!(!content.html.contains("<b>"), "{}", content.html);
            assert!(
                content.html.contains("&lt;b&gt;Ship Release&lt;/b&gt;"),
                "{}",
                content.html
            );
            assert!(
                content.html.contains("R&amp;D &lt;Sprint&gt;"),
                "{}",
                content.html
            );
        }
    }
}

//! Gov civic content for the W8 shell.
//!
//! The text is ported verbatim from the existing Russian civic pages in
//! `apps/gov/app/(civic)/**`, so the Rust shell and the Next.js front door serve
//! the same content during dual-run. Gov is Russian-only today, so the pages
//! carry no locale negotiation and no shared i18n catalog keys; the login
//! wording mirrors the ru shell-auth catalog (`i18n/ru/common.json` `login.*`)
//! without taking a dependency on the Social locale system.

/// Separator between the brand and the page name in the document title.
///
/// Same shape as the TypeScript `FLORA_TITLE_SEPARATOR`: two non-breaking
/// spaces, an en dash and two more non-breaking spaces. Ordinary spaces are
/// collapsed by HTML, and the long dash is not the Gov title separator.
pub const TITLE_SEPARATOR: &str = "\u{00A0}\u{00A0}\u{2013}\u{00A0}\u{00A0}";

/// Brand in the document title, header and footer.
pub const BRAND: &str = "Flora Gov";

/// Language of the civic pages.
pub const LANG: &str = "ru";

/// `og:locale` of the Russian pages.
pub const OG_LOCALE: &str = "ru_RU";

/// Root entry path of the committed route list.
pub const ENTRY_PATH: &str = "/";

/// Login path, mounted as the shell-owned no-JS auth form.
pub const LOGIN_PATH: &str = "/login";

/// `/overview` path.
pub const OVERVIEW_PATH: &str = "/overview";

/// `/constitution` path.
pub const CONSTITUTION_PATH: &str = "/constitution";

/// `/circles` path.
pub const CIRCLES_PATH: &str = "/circles";

/// `/journal` path.
pub const JOURNAL_PATH: &str = "/journal";

/// `/moderation` path.
pub const MODERATION_PATH: &str = "/moderation";

/// `/proposals` path.
pub const PROPOSALS_PATH: &str = "/proposals";

/// `/sortition` path.
pub const SORTITION_PATH: &str = "/sortition";

/// `/treasury` path.
pub const TREASURY_PATH: &str = "/treasury";

/// Where the `/` entry redirect lands: the auth form, matching `apps/gov/app/page.tsx`
/// (`redirect("/login")`); a live session is bounced on to `/overview` by the form.
pub const ENTRY_LOCATION: &str = LOGIN_PATH;

/// `id` of the `<main>` landmark; the skip link targets it.
pub const MAIN_ID: &str = "flora-main";

/// Skip link label.
pub const SKIP_LABEL: &str = "К содержанию";

/// Accessible name of the section navigation.
pub const NAV_LABEL: &str = "Разделы";

/// Heading of the civic 404 page.
pub const NOT_FOUND_LABEL: &str = "Страница не найдена";

/// Meta description of the civic 404 page.
pub const NOT_FOUND_DESCRIPTION: &str = "Запрошенная страница Flora Gov не найдена.";

/// Intro of the civic 404 page, followed by the list of open sections.
pub const NOT_FOUND_INTRO: &str = "Такой страницы на портале нет. Открытые разделы:";

// ---------------------------------------------------------------------------
// Shell-owned login form (`/login`)
// ---------------------------------------------------------------------------

/// `<h1>` and accessible name of the credential form.
pub const LOGIN_LABEL: &str = "Вход";

/// Meta description of the login page.
pub const LOGIN_DESCRIPTION: &str = "Вход во Flora Gov";

/// Intro above the credential form.
pub const LOGIN_INTRO: &str = "Используйте адрес электронной почты или номер телефона.";

/// Label of the identifier field.
pub const LOGIN_IDENTIFIER_LABEL: &str = "Почта или телефон";

/// Hint of the identifier field.
pub const LOGIN_IDENTIFIER_HINT: &str = "Адрес электронной почты или номер телефона";

/// Label of the password field.
pub const LOGIN_PASSWORD_LABEL: &str = "Пароль";

/// Label of the TOTP field on the two-factor challenge.
pub const LOGIN_TWO_FACTOR_LABEL: &str = "Код двухфакторной проверки";

/// Hint of the TOTP field.
pub const LOGIN_TWO_FACTOR_HINT: &str = "Шестизначный код из приложения-аутентификатора";

/// Submit label of the credential form.
pub const LOGIN_SUBMIT_LABEL: &str = "Войти";

/// Submit label of the two-factor challenge.
pub const LOGIN_TWO_FACTOR_SUBMIT_LABEL: &str = "Подтвердить";

/// Typed login failure shown above the form; the message never echoes input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginErrorKind {
    /// Wrong identifier/password pair.
    InvalidCredentials,
    /// The submitted TOTP code was rejected.
    InvalidTwoFactor,
    /// The form token expired, was replayed or did not match the form.
    FormExpired,
    /// The anonymous per-IP limit stopped the attempt.
    RateLimited,
    /// The auth upstream or the form runtime is unavailable.
    Unavailable,
}

impl LoginErrorKind {
    /// User-facing Russian message (same wording as the shell-auth catalog).
    #[must_use]
    pub const fn message(self) -> &'static str {
        match self {
            Self::InvalidCredentials => "Неверная почта, телефон или пароль.",
            Self::InvalidTwoFactor => "Неверный код двухфакторной проверки.",
            Self::FormExpired => "Форма устарела. Повторите попытку.",
            Self::RateLimited => "Слишком много попыток входа. Подождите минуту и повторите.",
            Self::Unavailable => "Вход временно недоступен. Повторите попытку позже.",
        }
    }
}

/// One body block of a civic page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    /// Plain paragraph.
    Paragraph(&'static str),
    /// Section subheading.
    Heading(&'static str),
    /// Unordered list.
    Unordered(&'static [&'static str]),
    /// Ordered list.
    Ordered(&'static [&'static str]),
}

/// One read-only civic page served by the shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CivicPage {
    /// Canonical route path.
    pub path: &'static str,
    /// Section label; also the `<h1>` and the document-title suffix.
    pub label: &'static str,
    /// Meta description, taken from the source page's first sentence.
    pub description: &'static str,
    /// Body blocks in reading order.
    pub blocks: &'static [Block],
}

impl CivicPage {
    /// Document title formatted as `Flora Gov  –  <label>`.
    #[must_use]
    pub fn title(&self) -> String {
        document_title(self.label)
    }
}

/// Formats a Gov document title with the shared separator.
#[must_use]
pub fn document_title(label: &str) -> String {
    format!("{BRAND}{TITLE_SEPARATOR}{label}")
}

/// Trellis surface id of a civic page that has an authored Gov layout.
///
/// The id names `design/layout/gov/<id>.json` and the generated
/// `flora-trellis-gov-<id>-*` box classes. Civic pages without an authored
/// layout return `None` and keep the plain article markup.
#[must_use]
pub fn trellis_surface(path: &str) -> Option<&'static str> {
    match path {
        OVERVIEW_PATH => Some("overview"),
        JOURNAL_PATH => Some("journal"),
        PROPOSALS_PATH => Some("proposals"),
        SORTITION_PATH => Some("sortition"),
        TREASURY_PATH => Some("treasury"),
        CIRCLES_PATH => Some("circles"),
        MODERATION_PATH => Some("moderation"),
        CONSTITUTION_PATH => Some("constitution"),
        _ => None,
    }
}

/// `/overview` — civic portal overview (`apps/gov/app/(civic)/overview/page.tsx`).
pub static OVERVIEW: CivicPage = CivicPage {
    path: OVERVIEW_PATH,
    label: "Обзор",
    description: "Flora Gov — гражданский портал Flora. Это отдельный продукт от социальной сети: \
                  другая витрина, тот же аккаунт.",
    blocks: &[
        Block::Paragraph(
            "Flora Gov — гражданский портал Flora. Это отдельный продукт от социальной сети: \
             другая витрина, тот же аккаунт.",
        ),
        Block::Paragraph(
            "Здесь читают конституцию и разбирают жалобы на сообщения. Текст переписки сервер \
             не видит. Лента, ключи и личные данные на этот портал не попадают.",
        ),
        Block::Paragraph(
            "Управление касается только общего: правил модерации, дефолтов продукта и изменений \
             протокола. Предложения, жребий, казна и круги появятся позже.",
        ),
    ],
};

/// `/constitution` — the Layer 0 constitution
/// (`apps/gov/app/(civic)/constitution/page.tsx`).
pub static CONSTITUTION: CivicPage = CivicPage {
    path: CONSTITUTION_PATH,
    label: "Конституция",
    description: "Слой 0 закрепляет конституцию индивидуального суверенитета: жёсткие права \
                  реализованы как технические инварианты.",
    blocks: &[
        Block::Paragraph(
            "Слой 0 закрепляет конституцию индивидуального суверенитета: жёсткие права \
             реализованы как технические инварианты. Никакое решение внутри FGP не расширяет \
             полномочия протокола за пределы перечисленных ниже не-полномочий. RFC, затрагивающий \
             этот перечень, автоматически считается конституционным и по умолчанию невалиден, \
             пока не пройдёт полный цикл конституционной поправки.",
        ),
        Block::Heading("Жёсткие права"),
        Block::Unordered(&[
            "Тайна переписки. Сервер хранит только ciphertext; ключей нет физически.",
            "Суверенитет ленты. Каждый ранжирующий компонент обязан иметь пользовательский \
             override и хронологический fallback.",
            "Переносимость данных. Полный машиночитаемый экспорт; идентичность равна ключам \
             пользователя и переносится между инсталляциями.",
            "Неотзываемость кода. Каждая выпущенная версия необратимо остаётся форкаемой \
             (AGPL-3.0-only).",
            "Проверяемость клиента. Воспроизводимые сборки и подписанные релизы, чтобы клиент \
             мог доказать отсутствие бэкдора.",
            "Отсутствие теневых санкций. Любое действие модерации видимо затронутому: правило, \
             доказательство и путь апелляции.",
            "Право не обновляться. Принудительный апгрейд клиента невозможен как санкция.",
        ]),
        Block::Heading("Не-полномочия"),
        Block::Paragraph("Никакое решение внутри FGP не может:"),
        Block::Ordered(&[
            "читать или выдавать содержимое E2E-переписки: ключей на сервере нет;",
            "изменять ранжирование ленты конкретного пользователя против его настроек;",
            "приватизировать код или данные: для выпущенного это юридически необратимо (AGPL);",
            "вводить теневые санкции (shadow ban, скрытое понижение без уведомления);",
            "конфисковать идентичность: бан ограничивает сервис, но не отбирает ключи и экспорт;",
            "вводить недобровольную монетизацию внимания (реклама в ленте, engagement-KPI как \
             цель оптимизации);",
            "обязывать клиентское сканирование контента (client-side scanning): граница модерации \
             E2E-пространства проходит исключительно по добровольной жалобе участника переписки;",
            "принуждать к установке конкретной версии клиента (право закреплять версию).",
        ]),
        Block::Heading("Идентичность"),
        Block::Paragraph(
            "Гражданская идентичность равна криптографическим ключам у пользователя; сервер \
             хранит аттестации, не контроль. Утрата устройства не равна утрате гражданства: \
             восстановление идёт через поручителей, с окном оспаривания, и не создаёт вторую \
             личность.",
        ),
        Block::Heading("Право на форк"),
        Block::Paragraph(
            "Последний контур конституции это право на выход. Форкаются код, данные и \
             спецификации, не бренд и обозначения. Журнал прозрачности и леджер вкладов публичны \
             и хеш-цепочны, чтобы форк мог пересчитать репутацию из сырых данных.",
        ),
    ],
};

/// `/moderation` — the civic moderation surface
/// (`apps/gov/app/(civic)/moderation/page.tsx`).
///
/// The source page is a live signed-in queue (claims, disclosure, sanctions). The
/// shell slice is read-only and no-JS, so it presents the same vocabulary —
/// queues, categories, statuses, verification, disclosure and the account-block
/// decision — without the live data plane.
pub static MODERATION: CivicPage = CivicPage {
    path: MODERATION_PATH,
    label: "Модерация",
    description: "Очереди модерации, категории жалоб и решение по блокировке аккаунта",
    blocks: &[
        Block::Paragraph(
            "Жалобы на сообщения разбирают в очередях модерации. Решение по заявке может \
             включать блокировку аккаунта.",
        ),
        Block::Heading("Очереди"),
        Block::Unordered(&["Открытые заявки", "Ваши заявки", "Ваши закрытые заявки"]),
        Block::Heading("Категории жалоб"),
        Block::Unordered(&["Злоупотребление", "Угрозы", "Спам", "CSAM", "Другое"]),
        Block::Heading("Статусы заявки"),
        Block::Unordered(&[
            "Открыта",
            "Занята",
            "Ожидает раскрытия",
            "Закрыта",
            "Отклонена",
        ]),
        Block::Heading("Верификация"),
        Block::Unordered(&["Верифицируемая", "Неверифицируемая"]),
        Block::Heading("Раскрытие"),
        Block::Paragraph(
            "Нет viewer-wrap на этот аккаунт. Запечатанное сообщение есть — ожидается раскрытие \
             от жалобщика.",
        ),
        Block::Heading("Решение"),
        Block::Unordered(&["Блокировка аккаунта", "Время", "Навсегда"]),
    ],
};

/// `/journal` — the append-only transparency journal
/// (`apps/gov/app/(civic)/journal/page.tsx`).
pub static JOURNAL: CivicPage = CivicPage {
    path: JOURNAL_PATH,
    label: "Журнал",
    description: "Все действия модерации слоёв L0–L4 и все события управления пишутся в \
                  append-only журнал с хеш-цепочкой",
    blocks: &[Block::Paragraph(
        "Все действия модерации слоёв L0–L4 и все события управления пишутся в append-only \
         журнал с хеш-цепочкой. Агрегаты (объёмы, категории, апелляции) открыты; выборочный \
         аудит журнала это регулярная задача сортиционных жюри. Заголовок журнала периодически \
         подписывают независимые наблюдатели (витнесс-косайнинг), и клиенты принимают журнал \
         только при совпадении косайнов, чтобы исключить split-view. Хеш заголовка якорится во \
         внешних независимых носителях: сговор витнессов может подделать будущее, но не прошлое \
         глубже последнего якоря.",
    )],
};

/// `/proposals` — the RFC pipeline (`apps/gov/app/(civic)/proposals/page.tsx`).
pub static PROPOSALS: CivicPage = CivicPage {
    path: PROPOSALS_PATH,
    label: "Предложения",
    description: "Предложение (RFC) проходит конвейер S0–S8",
    blocks: &[Block::Paragraph(
        "Предложение (RFC) проходит конвейер S0–S8: черновик по шаблону с ZK-залогом, триаж \
         формы (не вкуса) сортиционным жюри, структурирование графа аргументов и карты влияния, \
         анонимная делиберация, социократический consent gate, решение по классу обратимости \
         (R0–R3), имплементация с конформансом и time-lock, затем авто-экспирация и сверка \
         фактов с обещаниями. Подать черновик может любой верифицированный человек; круг и жюри \
         не запрещают подачу, только классифицируют и триажируют.",
    )],
};

/// `/sortition` — stratified jury selection
/// (`apps/gov/app/(civic)/sortition/page.tsx`).
pub static SORTITION: CivicPage = CivicPage {
    path: SORTITION_PATH,
    label: "Жребий",
    description: "Жребий входит в четыре канала легитимности",
    blocks: &[Block::Paragraph(
        "Жребий входит в четыре канала легитимности: сортиционные жюри со стратификацией гасят \
         лоббизм и окапывание элит. Жюри набирается из пула V2+ со стажем не менее 6 месяцев и \
         живым присутствием; мандат действует на один кейс, частота службы не больше четырёх \
         кейсов в год. Стратификация идёт по кластерам мнений, стажу и географии; состав заранее \
         неизвестен, поэтому подкупать «нужных людей» бессмысленно. Выбытие в ходе кейса \
         заменяется резервом той же страты.",
    )],
};

/// `/treasury` — the Commons treasury (`apps/gov/app/(civic)/treasury/page.tsx`).
pub static TREASURY: CivicPage = CivicPage {
    path: TREASURY_PATH,
    label: "Казна",
    description: "Казна Commons оплачивает инфраструктуру, аудиты, юридическую защиту и \
                  доступность",
    blocks: &[Block::Paragraph(
        "Казна Commons оплачивает инфраструктуру, аудиты, юридическую защиту и доступность так, \
         чтобы деньги не конвертировались во власть. Донат не покупает вес, приоритет триажа или \
         доступ: поступления смешиваются в общий пул, а бюджет проходит ту же двухключевую \
         модель, что и прочие решения. Казна не вправе покупать или продавать governance-права, \
         финансировать нарушение Слоя 0, скрывать категории расходов или брать долг с правом \
         влияния кредитора. Параметры экономического слоя FEP (включая LIV) протокол задаёт \
         отдельно; конвертация «деньги → власть» закрыта инвариантом.",
    )],
};

/// `/circles` — domain circles (`apps/gov/app/(civic)/circles/page.tsx`).
pub static CIRCLES: CivicPage = CivicPage {
    path: CIRCLES_PATH,
    label: "Круги",
    description: "Круг домена служит операционным органом тира T1+ внутри домена компетенции",
    blocks: &[Block::Paragraph(
        "Круг домена служит операционным органом тира T1+ внутри домена компетенции \
         (инженерия, безопасность протокола, политика модерации, продукт и интерфейс, \
         инфраструктура, документация и локализация, сообщество). Он принимает обратимые \
         решения R0/R1 своего домена процедурой согласия и связан с общим кругом двойной связью \
         через двух разных представителей. Общий круг занимается межкоординацией, календарём и \
         спорами о границах доменов и не может решать за домен. Кластеры живут своими локальными \
         правилами, но глобальный пол Слоя 0 им не отменить.",
    )],
};

/// Header navigation, in the source `GOV_NAV_ITEMS` order
/// (`apps/gov/app/_shell/gov_navigation.ts`).
///
/// The source header carries the two live tabs only; the other civic routes are
/// shell pages outside the header. Every entry is mounted, so no tab dead-ends.
pub static CIVIC_NAV: [&CivicPage; 2] = [&OVERVIEW, &MODERATION];

/// All mounted civic pages in the source `GOV_PAGE_ITEMS` order: the header
/// tabs first, then the shell pages. Used by the civic `404` list so every
/// mounted section stays reachable.
pub static CIVIC_PAGES: [&CivicPage; 8] = [
    &OVERVIEW,
    &MODERATION,
    &CONSTITUTION,
    &JOURNAL,
    &PROPOSALS,
    &SORTITION,
    &TREASURY,
    &CIRCLES,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_use_the_gov_separator() {
        assert_eq!(OVERVIEW.title(), format!("Flora Gov{TITLE_SEPARATOR}Обзор"));
        assert!(
            !OVERVIEW.title().contains('\u{2014}'),
            "the long dash is not the Gov title separator"
        );
        assert!(TITLE_SEPARATOR.starts_with('\u{00A0}'));
        assert!(TITLE_SEPARATOR.ends_with('\u{00A0}'));
        assert_eq!(
            document_title(LOGIN_LABEL),
            format!("Flora Gov{TITLE_SEPARATOR}Вход")
        );
    }

    #[test]
    fn civic_pages_are_unique_and_navigable() {
        assert_eq!(CIVIC_PAGES.len(), 8);
        assert_eq!(CIVIC_NAV.len(), 2);
        assert_eq!(CIVIC_NAV[0].path, OVERVIEW_PATH);
        assert_eq!(CIVIC_NAV[1].path, MODERATION_PATH);
        assert_eq!(ENTRY_LOCATION, LOGIN_PATH);
        let mut paths: Vec<&str> = CIVIC_PAGES.iter().map(|page| page.path).collect();
        paths.sort_unstable();
        paths.dedup();
        assert_eq!(paths.len(), CIVIC_PAGES.len(), "civic paths must be unique");
        for page in CIVIC_PAGES {
            assert!(!page.description.is_empty());
            assert!(!page.blocks.is_empty());
        }
    }

    #[test]
    fn login_errors_are_typed_and_distinct() {
        let messages = [
            LoginErrorKind::InvalidCredentials,
            LoginErrorKind::InvalidTwoFactor,
            LoginErrorKind::FormExpired,
            LoginErrorKind::RateLimited,
            LoginErrorKind::Unavailable,
        ]
        .map(LoginErrorKind::message);
        for message in messages {
            assert!(!message.is_empty());
        }
        let mut unique = messages.to_vec();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), messages.len(), "each error has its own text");
    }
}

//! Gov civic content for the first W8 shell slice.
//!
//! The text is ported verbatim from the existing Russian civic pages in
//! `apps/gov/app/(civic)/**`, so the Rust shell and the Next.js front door serve
//! the same content during dual-run. Gov is Russian-only today, so the pages
//! carry no locale negotiation and no shared i18n catalog keys.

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

/// Login path: recorded in the committed list, still served by Next.js.
pub const LOGIN_PATH: &str = "/login";

/// `/overview` path.
pub const OVERVIEW_PATH: &str = "/overview";

/// `/constitution` path.
pub const CONSTITUTION_PATH: &str = "/constitution";

/// Where the `/` entry redirect lands while `/login` is still served by
/// Next.js during dual-run.
pub const ENTRY_LOCATION: &str = OVERVIEW_PATH;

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

/// One read-only civic page served by the shell slice.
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

/// Civic pages mounted in this shell slice, in navigation order.
///
/// The header nav lists mounted routes only: a link to a recorded-but-unmounted
/// route (the source `GOV_NAV_ITEMS` has `/moderation` right after `/overview`)
/// would dead-end in the civic `404` during dual-run. Source nav order is
/// restored when the remaining civic routes mount.
pub static CIVIC_PAGES: [&CivicPage; 2] = [&OVERVIEW, &CONSTITUTION];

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
    }

    #[test]
    fn civic_pages_are_unique_and_navigable() {
        assert_eq!(CIVIC_PAGES.len(), 2);
        assert_eq!(CIVIC_PAGES[0].path, OVERVIEW_PATH);
        assert_eq!(CIVIC_PAGES[1].path, CONSTITUTION_PATH);
        assert_eq!(ENTRY_LOCATION, OVERVIEW_PATH);
        for page in CIVIC_PAGES {
            assert!(!page.description.is_empty());
            assert!(!page.blocks.is_empty());
        }
    }
}

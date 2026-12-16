use super::*;
use crate::lex::tokens;

fn read(source: &str) -> Vec<Declaration> {
    declarations(&tokens(source).unwrap()).unwrap()
}

fn class(declaration: &Declaration) -> &ClassLike {
    match &declaration.item {
        Item::Class(class) => class,
        other => panic!("not a class: {other:?}"),
    }
}

#[test]
fn functions_in_control_blocks_are_read_and_closures_are_not() {
    let found = read(
        "<?php\nif (! function_exists('collect')) {\n    /** @deprecated Use Collection::make() */\n    function collect($value = []) { return array_map(function ($x) { return $x; }, $value); }\n}\n$f = function () {};\nfunction &refs(): array { static $a = []; return $a; }\n",
    );
    let names: Vec<&str> = found
        .iter()
        .map(|declaration| match &declaration.item {
            Item::Function(function) => function.declared.name.as_str(),
            _ => "",
        })
        .collect();
    assert_eq!(names, ["collect", "refs"]);
    let Item::Function(collect) = &found[0].item else { unreachable!() };
    assert_eq!(collect.declared.doc.deprecated.as_deref(), Some("Use Collection::make()"));
    assert_eq!(collect.declared.line, 4);
    let Item::Function(refs) = &found[1].item else { unreachable!() };
    assert!(refs.callable.by_reference);
}

#[test]
fn namespaces_classes_and_members_are_read_with_their_modifiers() {
    let found = read(
        r#"<?php
declare(strict_types=1);
namespace Acme\Ledger;

use Countable;

#[Attribute(Attribute::TARGET_CLASS), Other]
final readonly class Ledger extends Base implements Countable, \IteratorAggregate
{
    use Macroable, Tappable { tap as protected; }

    public const string NAME = 'ledger', SHORT = 'l';
    final protected const LIMIT = PHP_INT_MAX - 1;
    private const SECRET = 1;
    public static ?self $instance = null;
    public private(set) int $count = 0;
    var $legacy;
    public string $label { get => strtoupper($this->label); set { $this->label = $value; } }

    public function __construct(
        #[\SensitiveParameter] public readonly string $name,
        protected (Countable&\Traversable)|null $entries = null,
        int &...$tags,
    ) {}

    abstract protected static function make(array $items = ['a' => [1, 2]]): static;
    function list(): array { return match (true) { default => [] }; }
}
"#,
    );
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].namespace, "Acme\\Ledger");
    let ledger = class(&found[0]);
    assert_eq!(ledger.declared.attributes, ["#[Attribute(Attribute::TARGET_CLASS)]", "#[Other]"]);
    assert!(ledger.modifiers.final_ && ledger.modifiers.readonly);
    assert_eq!(
        (ledger.extends.as_slice(), ledger.implements.as_slice()),
        (
            &["Base".to_owned()][..],
            &["Countable".to_owned(), "\\IteratorAggregate".to_owned()][..]
        )
    );
    assert_eq!(ledger.traits, ["Macroable", "Tappable"]);
    let summary: Vec<String> = ledger
        .members
        .iter()
        .map(|member| match member {
            Member::Constant(constant) => format!("const {:?} {} = {}", constant.written_type, constant.declared.name, constant.value),
            Member::Property(property) => format!(
                "property {:?} {:?} {} {:?} {:?}",
                property.modifiers.visibility, property.written_type, property.declared.name, property.default, property.hooks
            ),
            Member::Method(method) => format!(
                "method {} {} {:?}",
                method.declared.name,
                method.callable.parameters.len(),
                method.callable.returns
            ),
            Member::Case(case) => format!("case {}", case.declared.name),
        })
        .collect();
    assert_eq!(
        summary,
        [
            "const Some(\"string\") NAME = 'ledger'",
            "const Some(\"string\") SHORT = 'l'",
            "const None LIMIT = PHP_INT_MAX - 1",
            "const None SECRET = 1",
            "property Some(Public) Some(\"?self\") instance Some(\"null\") None",
            "property Some(Public) Some(\"int\") count Some(\"0\") None",
            "property Some(Public) None legacy None None",
            "property Some(Public) Some(\"string\") label None Some([\"get\", \"set\"])",
            "method __construct 3 None",
            // Its promoted parameters, each a property too.
            "property Some(Public) Some(\"string\") name None None",
            "property Some(Protected) Some(\"(Countable&\\\\Traversable)|null\") entries None None",
            "method make 1 Some(\"static\")",
            "method list 0 Some(\"array\")",
        ]
    );
    let Member::Property(count) = &ledger.members[5] else {
        unreachable!()
    };
    assert_eq!(count.modifiers.set, Some(Visibility::Private));
    let Member::Method(constructor) = &ledger.members[8] else {
        unreachable!()
    };
    let parameters = &constructor.callable.parameters;
    assert_eq!(parameters[0].attributes, ["#[\\SensitiveParameter]"]);
    assert!(parameters[0].promotion.is_some_and(|promotion| promotion.readonly));
    assert_eq!(parameters[1].written_type.as_deref(), Some("(Countable&\\Traversable)|null"));
    assert!(parameters[2].by_reference && parameters[2].variadic && parameters[2].promotion.is_none());
    let Member::Method(make) = &ledger.members[11] else {
        unreachable!()
    };
    assert!(make.modifiers.abstract_ && make.modifiers.static_);
    assert_eq!(make.callable.parameters[0].default.as_deref(), Some("['a' => [1, 2]]"));
}

#[test]
fn enums_interfaces_and_braced_namespaces_are_read() {
    let found = read(
        "<?php\nnamespace Acme { enum Kind: string implements HasLabel { case Credit = 'credit'; case Debit = 'debit'; const DEFAULT = self::Credit; public function label(): string { return ''; } } }\nnamespace { interface Store extends \\Countable, Acme\\HasLabel { public function get(string $key): mixed; } const VERSION = '1.0'; }\n",
    );
    let kind = class(&found[0]);
    assert_eq!((kind.kind, kind.backing.as_deref()), (ClassKind::Enum, Some("string")));
    assert!(matches!(&kind.members[0], Member::Case(case) if case.value.as_deref() == Some("'credit'")));
    assert_eq!(found[1].namespace, "");
    assert_eq!(class(&found[1]).extends, ["\\Countable", "Acme\\HasLabel"]);
    assert!(matches!(&found[2].item, Item::Constant(constant) if constant.value == "'1.0'"));
}

#[test]
fn an_unclosed_class_is_an_error_naming_its_line() {
    let error = declarations(&tokens("<?php\nclass A {\n    public function f() {}\n").unwrap()).unwrap_err();
    assert_eq!(error.to_string(), "line 3: the body of A is never closed");
}

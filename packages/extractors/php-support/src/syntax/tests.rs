use super::{Callee, ExprKind, Member, StmtKind, parse};

fn text<'a>(source: &'a str, span: &std::ops::Range<usize>) -> &'a str {
    &source[span.clone()]
}

#[test]
fn reads_an_anonymous_migration_class() {
    let source = r#"<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    protected $connection = 'pgsql';

    /**
     * Run the migrations.
     */
    public function up(): void
    {
        Schema::create('users', function (Blueprint $table) {
            $table->id();
            $table->string('email', 100)->unique()->nullable(false);
            $table->foreignId('team_id')->constrained()->cascadeOnDelete();
        });
    }

    public function down(): void
    {
        Schema::dropIfExists('users');
    }
};
"#;
    let statements = parse(source, "m.php").unwrap();
    assert!(matches!(&statements[0].kind, StmtKind::Use(imports) if imports[0].1 == "Migration"));
    let StmtKind::Return(Some(expr)) = &statements[3].kind else {
        panic!("{:?}", statements[3].kind)
    };
    let ExprKind::New {
        class: None,
        body: Some(class),
        ..
    } = &expr.kind
    else {
        panic!("not an anonymous class")
    };
    assert_eq!(class.extends, ["Migration"]);
    let Member::Property {
        name,
        default: Some(default),
        ..
    } = &class.members[0]
    else {
        panic!()
    };
    assert_eq!((name.as_str(), text(source, &default.span)), ("connection", "'pgsql'"));
    let Member::Method { function, modifiers } = &class.members[1] else {
        panic!()
    };
    assert_eq!(
        (function.name.as_deref(), modifiers.as_slice()),
        (Some("up"), ["public".to_owned()].as_slice())
    );
    let StmtKind::Expr(create) = &function.body[0].kind else { panic!() };
    let ExprKind::Call {
        callee: Callee::Static { name, .. },
        args,
    } = &create.kind
    else {
        panic!()
    };
    assert_eq!(name, "create");
    let ExprKind::Closure(closure) = &args[1].value.kind else {
        panic!()
    };
    assert_eq!(closure.params[0].name, "table");
    assert_eq!(closure.params[0].kind.as_deref(), Some("Blueprint"));
    let lines: Vec<&str> = closure.body.iter().map(|s| text(source, &s.span)).collect();
    assert_eq!(
        lines,
        [
            "$table->id();",
            "$table->string('email', 100)->unique()->nullable(false);",
            "$table->foreignId('team_id')->constrained()->cascadeOnDelete();"
        ]
    );
    assert_eq!(closure.body[2].line, 19);
}

#[test]
fn reads_route_chains_arrow_functions_and_named_arguments() {
    let source = r#"<?php
Route::middleware(['auth', 'verified'])->prefix('admin')->group(function () {
    Route::get('/users/{user}', [UserController::class, 'show'])->name('users.show')->whereNumber('user');
    Route::resource('photos', PhotoController::class)->only(['index', 'show']);
});
Route::get('/', fn () => view('welcome'));
return Application::configure(basePath: dirname(__DIR__))
    ->withRouting(web: __DIR__.'/../routes/web.php', health: '/up')
    ->create();
"#;
    let statements = parse(source, "routes/web.php").unwrap();
    assert_eq!(statements.len(), 3);
    let StmtKind::Expr(group) = &statements[0].kind else { panic!() };
    let ExprKind::Call {
        callee: Callee::Method { name, receiver, .. },
        args,
    } = &group.kind
    else {
        panic!()
    };
    assert_eq!(name, "group");
    assert!(text(source, &receiver.span).starts_with("Route::middleware(['auth', 'verified'])->prefix('admin')"));
    let ExprKind::Closure(closure) = &args[0].value.kind else {
        panic!()
    };
    assert_eq!(closure.body.len(), 2);
    let StmtKind::Expr(welcome) = &statements[1].kind else { panic!() };
    let ExprKind::Call { args, .. } = &welcome.kind else { panic!() };
    let ExprKind::Closure(arrow) = &args[1].value.kind else { panic!() };
    assert!(arrow.arrow);
    let StmtKind::Return(Some(app)) = &statements[2].kind else {
        panic!()
    };
    let ExprKind::Call {
        callee: Callee::Method { receiver, .. },
        ..
    } = &app.kind
    else {
        panic!()
    };
    let ExprKind::Call {
        callee: Callee::Method { name, .. },
        args,
    } = &receiver.kind
    else {
        panic!()
    };
    assert_eq!(name, "withRouting");
    let named: Vec<(&str, &str)> = args
        .iter()
        .map(|arg| (arg.name.as_deref().unwrap(), text(source, &arg.value.span)))
        .collect();
    assert_eq!(named, [("web", "__DIR__.'/../routes/web.php'"), ("health", "'/up'")]);
}

#[test]
fn reads_classes_control_flow_and_precedence() {
    let source = r#"<?php
declare(strict_types=1);

namespace App\Providers;

use Illuminate\Support\ServiceProvider;

final class RouteServiceProvider extends ServiceProvider implements Contract
{
    use Helpers;
    public const HOME = '/home';
    protected ?string $namespace = 'App\\Http\\Controllers';
    #[Override]
    public function boot(): void
    {
        if (! app()->isLocal() && $this->enabled) {
            $this->routes(static fn () => require base_path('routes/web.php'));
        } elseif ($x) {
            foreach (['a', 'b'] as $key => $name) { echo $name; }
        } else {
            try { risky(); } catch (\Throwable $e) { report($e); } finally { done(); }
        }
        $total = 1 + 2 * 3 . 'x';
        $value = $a ?? $b ? $c : $d;
    }
}
"#;
    let statements = parse(source, "app/Providers/RouteServiceProvider.php").unwrap();
    assert!(matches!(&statements[0].kind, StmtKind::Other));
    assert!(matches!(&statements[1].kind, StmtKind::Namespace { name, body: None } if name == "App\\Providers"));
    let StmtKind::Class(class) = &statements[3].kind else { panic!() };
    assert_eq!(class.name.as_deref(), Some("RouteServiceProvider"));
    assert_eq!(class.implements, ["Contract"]);
    assert!(matches!(&class.members[0], Member::Other { .. }));
    assert!(matches!(&class.members[1], Member::Constant { name, .. } if name == "HOME"));
    let Member::Property {
        name,
        default: Some(default),
        ..
    } = &class.members[2]
    else {
        panic!()
    };
    assert_eq!(name, "namespace");
    assert!(matches!(&default.kind, ExprKind::String { value, .. } if value == "App\\Http\\Controllers"));
    let Member::Method { function, .. } = &class.members[3] else {
        panic!()
    };
    let StmtKind::If { branches, otherwise } = &function.body[0].kind else {
        panic!()
    };
    assert_eq!(branches.len(), 2);
    let ExprKind::Binary { op, left, .. } = &branches[0].0.kind else {
        panic!()
    };
    assert_eq!(op, "&&");
    assert!(matches!(&left.kind, ExprKind::Unary { op, .. } if op == "!"));
    assert!(matches!(&branches[1].1[0].kind, StmtKind::Loop { keyword, header, .. } if keyword == "foreach" && header.len() == 3));
    assert!(matches!(&otherwise.as_ref().unwrap()[0].kind, StmtKind::Try { catches, finally: Some(_), .. } if catches.len() == 1));
    let StmtKind::Expr(total) = &function.body[1].kind else { panic!() };
    let ExprKind::Assign { value, .. } = &total.kind else { panic!() };
    // `.` binds more loosely than `+`, which binds more loosely than `*`.
    let ExprKind::Binary { op, left, .. } = &value.kind else { panic!() };
    assert_eq!((op.as_str(), text(source, &left.span)), (".", "1 + 2 * 3"));
    let StmtKind::Expr(choice) = &function.body[2].kind else { panic!() };
    let ExprKind::Assign { value, .. } = &choice.kind else { panic!() };
    assert!(
        matches!(&value.kind, ExprKind::Ternary { condition, .. } if matches!(&condition.kind, ExprKind::Binary { op, .. } if op == "??"))
    );
}

#[test]
fn a_statement_it_cannot_read_is_unparsed_and_the_rest_is_read() {
    let source = "<?php\nRoute::get('/a', 'A@a');\nRoute::get('/b' 'B@b');\n$x = match ($y) { 1 => 'a', default => 'b' };\nRoute::get('/c', 'C@c');\n";
    let statements = parse(source, "routes/web.php").unwrap();
    let kinds: Vec<&str> = statements
        .iter()
        .map(|s| match &s.kind {
            StmtKind::Expr(_) => "expr",
            StmtKind::Unparsed(_) => "unparsed",
            _ => "other",
        })
        .collect();
    assert_eq!(kinds, ["expr", "unparsed", "expr", "expr"]);
    assert_eq!(text(source, &statements[1].span), "Route::get('/b' 'B@b');");
    assert_eq!(statements[3].line, 5);
}

#[test]
fn reads_named_classes_enums_and_alternative_syntax() {
    let source = r#"<?php
enum Status: string { case Draft = 'draft'; case Published = 'published'; }
class CreateUsersTable extends Migration {
    public function up() {
        if ($ready):
            Schema::drop('a');
        else:
            Schema::drop('b');
        endif;
        switch ($x) { case 1: run(); break; default: other(); }
    }
}
interface Shape { public function area(): float; }
"#;
    let statements = parse(source, "a.php").unwrap();
    assert!(matches!(&statements[0].kind, StmtKind::Class(class) if class.kind == "enum" && class.members.len() == 2));
    let StmtKind::Class(class) = &statements[1].kind else { panic!() };
    let Member::Method { function, .. } = &class.members[0] else {
        panic!()
    };
    assert!(
        matches!(&function.body[0].kind, StmtKind::If { branches, otherwise: Some(otherwise) } if branches.len() == 1 && otherwise.len() == 1)
    );
    assert!(matches!(&function.body[1].kind, StmtKind::Loop { keyword, body, .. } if keyword == "switch" && body.len() == 3));
    assert!(matches!(&statements[2].kind, StmtKind::Class(class) if class.kind == "interface"));
}

#[test]
fn pathological_nesting_is_unparsed_rather_than_overflowing() {
    let deep = format!(
        "<?php\n$x = {}1{};\nRoute::get('/a', A::class);\n",
        "(".repeat(5000),
        ")".repeat(5000)
    );
    let statements = parse(&deep, "routes/web.php").unwrap();
    assert!(
        matches!(&statements[0].kind, StmtKind::Unparsed(reason) if reason.contains("nested too deeply")),
        "{statements:?}"
    );
    assert!(matches!(&statements[1].kind, StmtKind::Expr(_)), "{statements:?}");
    let blocks = format!("<?php\n{}{}\nRoute::get('/b', B::class);\n", "{".repeat(5000), "}".repeat(5000));
    let statements = parse(&blocks, "routes/web.php").unwrap();
    assert!(
        matches!(statements.last().map(|s| &s.kind), Some(StmtKind::Expr(_))),
        "{statements:?}"
    );
}

#[test]
fn a_typed_class_constant_is_read_and_its_class_kept() {
    let source =
        "<?php\nreturn new class extends Migration {\n    private const string TABLE = 'tickets';\n    public function up(): void {}\n};\n";
    let statements = parse(source, "m.php").unwrap();
    let text = format!("{statements:?}");
    assert!(text.contains("name: \"TABLE\"") && text.contains("\"up\""), "{text}");
}

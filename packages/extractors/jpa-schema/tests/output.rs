//! jpa-schema's output, pinned: the extraction (or failure) and the diagnostics it writes for each fixture and input,
//! byte for byte, so a change to how it is built can prove its output unchanged.

use projections_extractor_jpa_schema::collect;
use projections_extractor_sdk::{repository_files, testing};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").canonicalize().unwrap()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// Compares `actual` with the file at `path`, byte for byte, or writes it there with `PROJECTIONS_UPDATE_GOLDEN=1`.
fn golden(path: &Path, actual: &str) {
    if std::env::var("PROJECTIONS_UPDATE_GOLDEN").as_deref() == Ok("1") {
        fs::write(path, actual).unwrap();
        return;
    }
    let expected =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}; set PROJECTIONS_UPDATE_GOLDEN=1 to write it", path.display()));
    assert!(
        expected == actual,
        "{} differs from the output; set PROJECTIONS_UPDATE_GOLDEN=1 to accept:\n{actual}",
        path.display()
    );
}

/// Pins what collecting `root` with `inputs` writes: the extraction as `<name>.json` (or the failure as `<name>.txt`),
/// and its diagnostics as `<name>.diagnostics.txt` when it has any.
fn check(name: &str, root: &Path, inputs: Value) {
    let goldens = fixtures().join("goldens");
    fs::create_dir_all(&goldens).unwrap();
    let files = repository_files(root).unwrap();
    let definition = json!({"id": "schema", "extractor": "jpa-schema", "inputs": inputs});
    let cx = testing::context(root, definition).with_files(files);
    match testing::extract(&cx, collect) {
        Ok(extraction) => golden(
            &goldens.join(format!("{name}.json")),
            &format!("{}\n", serde_json::to_string_pretty(&extraction).unwrap()),
        ),
        Err(error) => golden(&goldens.join(format!("{name}.txt")), &format!("{error:#}\n")),
    }
    let diagnostics = cx.diagnostics();
    let file = goldens.join(format!("{name}.diagnostics.txt"));
    if !diagnostics.is_empty() || file.exists() {
        golden(&file, &diagnostics);
    }
}

/// Mappings beside the clinic's, each its own application, that exercise what it doesn't.
const SCENARIOS: [(&str, &[(&str, &str)]); 12] = [
    (
        "names",
        &[(
            "Writer.java",
            r#"import jakarta.persistence.*;
import java.util.*;
@Entity(name = "Author") @Table(schema = "library", catalog = "main") class Writer {
    @Id Long id;
    @ManyToMany Set<Book> books;
    @OneToMany List<Prize> prizes;
    @OneToMany @JoinTable(name = "WriterAwards", schema = "library") List<Prize> awards;
}
@Entity class Book { @Id @Column(name = "isbn") String code; @ManyToMany(mappedBy = "books") Set<Writer> authors; }
@Entity class Prize { @Id Long id; String prizeName; }
"#,
        )],
    ),
    (
        "quoted",
        &[(
            "Order.java",
            r#"import jakarta.persistence.*;
@Entity @Table(name = "\"OrderHeader\"", schema = "`Sales`") class Order {
    @Id @Column(name = "`OrderId`") Long id;
    @Column(name = "\"placedAt\"") java.time.Instant placedAt;
    String customerName;
}
"#,
        )],
    ),
    (
        "ids",
        &[(
            "Model.java",
            r#"import jakarta.persistence.*;
@Embeddable class LineId { Long orderId; @Column(name = "line_no") int number; }
@Entity class Purchase { @Id Long id; }
@Entity class Line {
    @EmbeddedId @AttributeOverride(name = "orderId", column = @Column(name = "purchase_id")) LineId key;
    String sku;
}
@Entity @IdClass(SlotKey.class) class Slot { @Id String room; @Id int hour; }
@Entity class Receipt { @Id @OneToOne @JoinColumn(name = "purchase_id") Purchase purchase; String total; }
@Entity class Note { @Id Long id; @ManyToOne Line<?> line; @ManyToOne @JoinColumn(name = "receipt", referencedColumnName = "purchase_id") Receipt receipt; }
"#,
        )],
    ),
    (
        "inheritance",
        &[(
            "Model.java",
            r#"import jakarta.persistence.*;
@Entity @Inheritance(strategy = InheritanceType.TABLE_PER_CLASS) abstract class Account { @Id Long id; String owner; }
@Entity class Savings extends Account { double rate; }
@Entity class Checking extends Account { }
@Entity @DiscriminatorColumn(name = "vehicleKind", discriminatorType = DiscriminatorType.INTEGER) class Vehicle { @Id Long id; }
@Entity class Car extends Vehicle { int seatCount; }
"#,
        )],
    ),
    (
        "extras",
        &[
            (
                "db/Names.kt",
                "package app.db\nobject Names { const val TABLE = \"ledger_\" + SUFFIX }\nconst val SUFFIX = \"entries\"\n",
            ),
            (
                "model/Entry.kt",
                r#"package app.model
import app.db.Names
import jakarta.persistence.*
import org.hibernate.annotations.ColumnDefault
import org.hibernate.annotations.OnDelete
import org.hibernate.annotations.OnDeleteAction
@Entity
@Table(name = Names.TABLE, indexes = [Index(name = "ix_recent", columnList = "postedOn DESC, amount", unique = true)], uniqueConstraints = [UniqueConstraint(columnNames = ["bookId", "postedOn"])])
class Entry(
    @Id val id: Long = 0,
    @Column(name = "postedOn") @ColumnDefault("now()") val postedOn: java.time.LocalDate? = null,
    val amount: Long = 0,
    @ManyToOne @OnDelete(action = OnDeleteAction.CASCADE)
    @JoinColumn(name = "bookId", foreignKey = ForeignKey(name = "fk_entry_book")) val book: Book? = null,
)
@Entity class Book(@Id val id: Long = 0)
"#,
            ),
        ],
    ),
    (
        "unresolved",
        &[(
            "Item.java",
            "import jakarta.persistence.*;\n@Entity @Table(name = Missing.NAME) class Item { @Id Long id; @ManyToOne Vendor vendor; }\n",
        )],
    ),
    (
        "embeddables",
        &[(
            "Cart.java",
            r#"import jakarta.persistence.*;
import java.util.List;
@Embeddable class Line { int quantity; @ManyToOne @JoinColumn(name = "product_ref") Product product; }
@Entity class Product { @Id Long id; }
@Entity class Cart {
    @Id Long id;
    @ElementCollection
    @CollectionTable(name = "cart_lines", indexes = @Index(name = "ix_lines_product", columnList = "product_ref"))
    @AssociationOverride(name = "product", joinColumns = @JoinColumn(name = "item_ref"))
    List<Line> lines;
    @ElementCollection List<String> couponCodes;
}
"#,
        )],
    ),
    (
        "templates",
        &[(
            "Order.kt",
            r#"package shop
import jakarta.persistence.*
const val PREFIX = "app_"
@Entity @Table(name = Order.TABLE) class Order(@Id val id: Long = 0) {
    companion object Names { const val TABLE = "${PREFIX}orders" }
}
@Entity @Table(name = "$PREFIX${'$'}lines") class Line(@Id val id: Long = 0, @Column(name = "${PREFIX.lowercase()}x") val x: String = "")
"#,
        )],
    ),
    (
        "owners",
        &[(
            "Model.java",
            r#"import jakarta.persistence.*;
import java.util.Set;
@Entity class Writer { @Id Long id; @ManyToMany Set<Book> books; }
@Entity class Reader { @Id Long id; @ManyToMany Set<Book> books; }
@Entity class Book { @Id Long id; @ManyToMany(mappedBy = "books") Set<Writer> authors; }
"#,
        )],
    ),
    (
        "collections",
        &[(
            "Customer.java",
            r#"import jakarta.persistence.*;
import java.util.*;
@Embeddable class Address { @Column(nullable = false) String street; int number; }
@Embeddable class Note { String text; }
@Entity class Customer {
    @Id Long id;
    @ElementCollection(targetClass = Address.class) List addresses;
    @ElementCollection Set<Address> homes;
    @ElementCollection Set<Note> notes;
}
"#,
        )],
    ),
    (
        "quoted-joins",
        &[(
            "Order.java",
            r#"import jakarta.persistence.*;
import java.util.*;
@Entity @Table(name = "\"OrderHeader\"") class Order {
    @Id Long id;
    @ManyToMany Set<Product> products;
    @OneToMany List<Coupon> appliedCoupons;
    @ManyToMany @JoinTable(name = "\"OrderTags\"") Set<Tag> tags;
}
@Entity @Table(name = "`ProductItem`") class Product { @Id Long id; @ManyToMany(mappedBy = "products") Set<Order> orders; }
@Entity class Coupon { @Id String code; }
@Entity @Table(name = "tag_values") class Tag { @Id Long id; }
"#,
        )],
    ),
    (
        "joined",
        &[
            (
                "Model.java",
                r#"import jakarta.persistence.*;
@Entity class Badge { @Id Long id; }
@Entity class Person { @Id Long id; @OneToOne(mappedBy = "") Badge badge; }
@IdClass(Key.class) @Entity @Inheritance(strategy = InheritanceType.JOINED) class Shape { @Id String a; @Id int b; }
@Entity
@PrimaryKeyJoinColumns(value = {
    @PrimaryKeyJoinColumn(name = "b_fk", referencedColumnName = "b"),
    @PrimaryKeyJoinColumn(name = "a_fk", referencedColumnName = "a")
}, foreignKey = @ForeignKey(name = "fk_circle_shape"))
class Circle extends Shape { double radius; }
@Entity @PrimaryKeyJoinColumns(value = {}, foreignKey = @ForeignKey(ConstraintMode.NO_CONSTRAINT))
class Square extends Shape { }
@Entity class Triangle extends Shape { double baseLength; }
"#,
            ),
            (
                "Counter.kt",
                "import jakarta.persistence.*\n@Entity class Counter(@Id var id: kotlin.Long = 0, var count: kotlin.Int = 0)\n",
            ),
        ],
    ),
];

#[test]
fn jpa_schema_output_is_pinned() {
    let clinic = fixtures().join("clinic");
    check("clinic", &clinic, json!({}));
    check("clinic-spring-boot", &clinic, json!({"naming": "spring-boot"}));
    check("clinic-kotlin", &clinic, json!({"sources": ["src/main/kotlin"]}));
    check(
        "clinic-billing",
        &clinic,
        json!({"sources": "src/main/java/**/billing/*.java", "exclude": ["**/Cash*.java"], "naming": "spring-boot"}),
    );
    check("clinic-missing", &clinic, json!({"sources": ["services/api/src/main/java"]}));
    check("clinic-invalid-naming", &clinic, json!({"naming": "snake"}));

    let scratch = tempfile::tempdir().unwrap();
    let root = |name: &str| {
        let root = scratch.path().canonicalize().unwrap().join(name);
        fs::create_dir_all(&root).unwrap();
        root
    };
    for (name, files) in SCENARIOS {
        let at = root(name);
        for (path, text) in files {
            write(&at, path, text);
        }
        check(name, &at, json!({}));
        check(&format!("{name}-spring-boot"), &at, json!({"naming": "spring-boot"}));
    }

    let invalid = root("invalid");
    write(
        &invalid,
        "Broken.java",
        "import jakarta.persistence.*;\n@Entity class Broken { @Id Long id;\n",
    );
    check("invalid", &invalid, json!({}));

    let empty = root("empty");
    write(&empty, "README.md", "No sources yet\n");
    check("empty", &empty, json!({}));
}

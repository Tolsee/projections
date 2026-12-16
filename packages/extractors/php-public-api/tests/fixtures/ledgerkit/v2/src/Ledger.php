<?php

declare(strict_types=1);

namespace Acme\Ledger;

use Acme\Ledger\Concerns\HasMemo;
use Countable;
use IteratorAggregate;
use Traversable;

/**
 * A ledger of entries.
 *
 * @api
 */
class Ledger implements Countable, IteratorAggregate
{
    use HasMemo;

    public const MAX_ENTRIES = 2000;

    public const CURRENCIES = ['USD' => 'US dollar', 'EUR' => 'Euro', 'GBP' => 'Pound sterling', 'JPY' => 'Japanese yen', 'CHF' => 'Swiss franc'];

    final protected const int ROUNDING = PHP_ROUND_HALF_UP;

    private const SALT = 'ledger';

    public static ?self $default = null;

    public private(set) int $version = 1;

    /** @var list<Entry> */
    protected array $entries = [];

    public function __construct(
        public readonly string $name,
        protected Kind $kind = Kind::Credit,
    ) {
    }

    #[\Deprecated('Open ledgers with the helper function instead', since: '2.0')]
    public static function open(string $name, Kind ...$kinds): static
    {
        return new static($name);
    }

    public function post(Entry $entry, bool $strict): void
    {
        $this->entries[] = $entry;
    }

    public function find(int|string $id): ?Entry
    {
        return $this->entries[$id];
    }

    public function reverse(Entry $entry, ?string $memo = null): Entry
    {
        return $entry;
    }

    public function &totals(array &$into = []): array
    {
        return $into;
    }

    public function count(): int
    {
        return count($this->entries);
    }

    public function getIterator(): Traversable
    {
        yield from $this->entries;
    }

    protected function balance(?Kind $kind = null, (Countable&Traversable)|null $only = null): int
    {
        return 0;
    }

    /** @internal Used by the formats. */
    public function rows(): array
    {
        return [];
    }

    private function checksum(): string
    {
        return self::SALT;
    }
}

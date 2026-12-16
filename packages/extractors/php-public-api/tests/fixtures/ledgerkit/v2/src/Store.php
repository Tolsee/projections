<?php

namespace Acme\Ledger;

interface Store extends \Countable
{
    const VERSION = 1;

    public function load(string $name): ?Ledger;

    public function save(Ledger $ledger): void;

    public function delete(string $name): bool;
}

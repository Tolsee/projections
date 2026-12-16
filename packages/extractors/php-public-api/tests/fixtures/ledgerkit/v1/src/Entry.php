<?php

namespace Acme\Ledger;

final readonly class Entry
{
    public function __construct(
        public int $amount,
        public Kind $kind,
        public string $note = '',
    ) {
    }

    public function withNote(string $note): self
    {
        return new self($this->amount, $this->kind, $note);
    }

    protected function cents(): int
    {
        return $this->amount * 100;
    }
}

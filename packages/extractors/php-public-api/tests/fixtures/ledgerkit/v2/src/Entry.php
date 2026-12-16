<?php

namespace Acme\Ledger;

final readonly class Entry
{
    public function __construct(
        public int $amount,
        public Kind $kind,
        public string $note = '',
        public ?string $memo = null,
    ) {
    }

    /**
     * @deprecated Use a new Entry with the note instead.
     */
    public function withNote(string $note): self
    {
        return new self($this->amount, $this->kind, $note);
    }

    protected function cents(): int
    {
        return $this->amount * 100;
    }
}

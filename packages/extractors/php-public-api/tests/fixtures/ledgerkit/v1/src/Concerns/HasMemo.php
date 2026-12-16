<?php

namespace Acme\Ledger\Concerns;

trait HasMemo
{
    protected ?string $memo = null;

    public function memo(): ?string
    {
        return $this->memo;
    }

    abstract public function count(): int;
}

<?php

namespace Acme\Ledger;

enum Kind: string implements HasLabel
{
    case Credit = 'credit';
    case Debit = 'debit';
    case Transfer = 'transfer';

    const DEFAULT = self::Credit;

    public function label(): string
    {
        return ucfirst($this->value);
    }
}

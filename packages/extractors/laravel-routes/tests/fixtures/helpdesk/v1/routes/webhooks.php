<?php

use App\Http\Controllers\Webhooks\MailWebhookController;
use App\Http\Controllers\Webhooks\StripeWebhookController;
use Illuminate\Support\Facades\Route;

Route::post('/stripe', StripeWebhookController::class)->name('stripe');

foreach (['postmark', 'mailgun'] as $provider) {
    Route::post("/mail/{$provider}", [MailWebhookController::class, 'handle'])->name("mail.{$provider}");
}

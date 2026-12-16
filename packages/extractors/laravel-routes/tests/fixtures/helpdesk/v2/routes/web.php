<?php

use App\Http\Controllers\Admin;
use App\Http\Controllers\CommentController;
use App\Http\Controllers\DashboardController;
use App\Http\Controllers\Settings\ProfileController;
use App\Http\Controllers\TicketController;
use Illuminate\Support\Facades\Route;

Route::get('/', function () {
    return view('welcome');
})->name('home');

Route::view('/about', 'about')->name('about');
Route::redirect('/help', '/docs/getting-started');

Route::middleware(['auth', 'verified'])->group(function () {
    Route::get('/dashboard', DashboardController::class)->name('dashboard');

    Route::resource('tickets', TicketController::class)
        ->middlewareFor('destroy', 'can:delete,ticket');
    Route::resource('tickets.comments', CommentController::class)
        ->only(['store', 'update', 'destroy'])
        ->shallow();
    Route::post('/tickets/{ticket}/assign', [TicketController::class, 'assign'])
        ->name('tickets.assign')
        ->whereNumber('ticket');
    Route::patch('/tickets/{ticket}/close', [TicketController::class, 'close'])
        ->name('tickets.close')
        ->whereNumber('ticket');

    Route::singleton('settings/profile', ProfileController::class);
});

Route::prefix('admin')->name('admin.')->middleware(['auth', 'can:administer', 'password.confirm'])->group(function () {
    Route::controller(Admin\TeamController::class)->group(function () {
        Route::get('/teams', 'index')->name('teams.index');
        Route::get('/teams/{team:slug}', 'show')->name('teams.show');
        Route::delete('/teams/{team:slug}', 'destroy')->name('teams.destroy');
    });

    Route::get('/reports/{period}', [Admin\ReportController::class, 'show'])
        ->whereIn('period', ['week', 'month', 'quarter'])
        ->name('reports.show');
});

Route::domain('{team}.status.example.test')->group(function () {
    Route::get('/', [\App\Http\Controllers\StatusPageController::class, 'show'])->name('status.show');
});

if (app()->environment('local')) {
    Route::get('/dev/mail-preview', \App\Http\Controllers\Dev\MailPreviewController::class);
}

Route::feeds();

require __DIR__.'/auth.php';

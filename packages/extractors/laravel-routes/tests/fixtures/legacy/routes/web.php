<?php

use Illuminate\Support\Facades\Route;

Route::get('/', 'HomeController@index')->name('home');

Route::group(['prefix' => 'account', 'as' => 'account.', 'middleware' => 'auth'], function () {
    Route::get('/', 'AccountController@show')->name('show');
    Route::resource('invoices', 'Billing\\InvoiceController', ['only' => ['index', 'show']]);
});

Auth::routes(['register' => false]);

<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Database\Schema\Blueprint;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        Schema::table('attachments', function (Blueprint $table) {
            $table->dropColumn('mime_type');
            $table->string('content_type', 127)->nullable()->after('path');
        });

        Schema::table('users', function (Blueprint $table) {
            $table->timestamp('last_seen_at')->nullable()->index();
        });

        Schema::table('teams', function (Blueprint $table) {
            $table->softDeletes();
        });
    }

    public function down(): void
    {
        //
    }
};

export class EditError extends Error {
    code;
    constructor(code, message) {
        super(message);
        this.code = code;
        this.name = 'EditError';
    }
}
